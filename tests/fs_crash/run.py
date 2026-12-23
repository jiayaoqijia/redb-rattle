# Copyright 2026 The redb-rattle Authors
# SPDX-License-Identifier: GPL-3.0-only
"""Crashes a real file system under the store, with the kernel's dm-log-writes target.

Run as root on Linux: python3 run.py FS_CRASH_PROGRAM WORKDIR FSTYPE COMMITS SEED [COMPACT_EVERY]

1. Two loop files in WORKDIR: the data device, zeroed, and the log device. dm-log-writes over them records every write,
   flush and FUA that reaches the data device, in the order in which they complete.
2. mkfs (without discards), mount, and `fs_crash write` makes a store in it and commits COMMITS transactions. After
   each commit returns, this script puts a mark `cN` in the log, so that each point of the log is known to be during
   commit N+1, after commit N returned.
3. It reads the log, and checks that replaying all of it gives the data device's bytes.
4. For many points of the log it makes a crash image: everything up to the point, and then, as a crash may leave a
   disk's volatile cache, also images that keep only some of the writes since the last flush (writes with FUA are
   always kept). Each image is mounted (the file system replays its journal), and `fs_crash read` opens the store with
   the proved program. It has to hold the state of commit N or of commit N+1.
5. With COMPACT_EVERY, after every that many commits the program compacts the file (`compact_file`: a new file, synced,
   renamed over the old one, and the folder synced). A compaction keeps the map, so a crash during one has to leave the
   state of the commit before it; the points between the marks `kN` and `zN` are counted apart.

It prints the counts. It removes its mounts, devices and loop files at the end, also after an error.
"""
import os, random, struct, subprocess, sys, shutil

MAGIC = 0x6A736677736872
FLUSH, FUA, DISCARD, MARK = 1, 2, 4, 8


def sh(*args, check=True, capture=False):
    r = subprocess.run(list(args), check=check, capture_output=capture, text=True)
    return r.stdout if capture else r.returncode


def read_log(path):
    """The entries of a dm-log-writes log: (flags, sector, nr_sectors, data or mark text)."""
    f = open(path, 'rb')
    head = f.read(32)
    magic, version, nr, sectorsize = struct.unpack('<QQQI', head[:28])
    assert magic == MAGIC, 'not a log'
    out, block = [], 1
    for _ in range(nr):
        f.seek(block * sectorsize)
        h = f.read(sectorsize)
        sector, nsec, flags, dlen = struct.unpack('<QQQQ', h[:32])
        block += 1
        if flags & MARK:
            out.append((flags, sector, nsec, h[32:32 + dlen].decode()))
            block += nsec
            continue
        data = b''
        if not (flags & DISCARD) and nsec:
            f.seek(block * sectorsize)
            data = f.read(nsec * sectorsize)
            block += nsec
        out.append((flags, sector, nsec, data))
    return out, sectorsize


def apply(img, entries, sectorsize):
    for flags, sector, nsec, data in entries:
        if flags & MARK or not data:
            continue
        img.seek(sector * sectorsize)
        img.write(data)


def main():
    prog, work, fstype, commits, seed = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5])
    every = int(sys.argv[6]) if len(sys.argv) > 6 else 0
    size_mb = 64 if fstype == 'ext4' else 320
    os.makedirs(work, exist_ok=True)
    data, log, mnt = f'{work}/data.img', f'{work}/log.img', f'{work}/mnt'
    os.makedirs(mnt, exist_ok=True)
    name = 'redb-rc-lw'
    loops, mapped, mounted = [], False, []
    loaded = False
    try:
        if 'log-writes' not in sh('dmsetup', 'targets', capture=True):
            sh('modprobe', 'dm_log_writes')
            loaded = True
        with open(data, 'wb') as f:
            f.truncate(size_mb << 20)
        with open(log, 'wb') as f:
            f.truncate(4 * size_mb << 20)
        dd = sh('losetup', '--show', '-f', data, capture=True).strip(); loops.append(dd)
        ld = sh('losetup', '--show', '-f', log, capture=True).strip(); loops.append(ld)
        sectors = int(sh('blockdev', '--getsz', dd, capture=True))
        sh('dmsetup', 'create', name, '--table', f'0 {sectors} log-writes {dd} {ld}'); mapped = True
        dev = f'/dev/mapper/{name}'
        if fstype == 'ext4':
            sh('mkfs.ext4', '-q', '-E', 'nodiscard', dev)
        else:
            sh('mkfs.xfs', '-q', '-K', dev)
        sh('dmsetup', 'message', name, '0', 'mark', 'mkfs')
        sh('mount', '-t', fstype, dev, mnt); mounted.append(mnt)
        w = subprocess.Popen([prog, 'write', f'{mnt}/store.rdb', str(seed)], stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, text=True)
        states, sizes = [], []
        for n in range(commits + 1):
            line = w.stdout.readline().split()
            assert line and line[0] == 'STATE' and int(line[1]) == n, line
            states.append(line[2])
            sh('dmsetup', 'message', name, '0', 'mark', f'c{n}')
            if every and n and n % every == 0 and n < commits:
                sh('dmsetup', 'message', name, '0', 'mark', f'k{n}')
                w.stdin.write('compact\n'); w.stdin.flush()
                line = w.stdout.readline().split()
                assert line and line[0] == 'COMPACTED' and int(line[1]) == n and line[2] == states[n], line
                sizes.append((int(line[3]), int(line[4])))
                sh('dmsetup', 'message', name, '0', 'mark', f'z{n}')
            if n < commits:
                w.stdin.write('\n'); w.stdin.flush()
        w.stdin.close(); w.wait()
        sh('umount', mnt); mounted.remove(mnt)
        sh('dmsetup', 'remove', name); mapped = False
        entries, ss = read_log(ld)
        # Replaying the whole log has to give the data device.
        full = f'{work}/full.img'
        with open(full, 'wb') as f:
            f.truncate(size_mb << 20)
        with open(full, 'r+b') as f:
            apply(f, entries, ss)
        same = sh('cmp', '-s', full, dd, check=False) == 0
        os.remove(full)
        print(f'{fstype}: {len(entries)} log entries, {len(states)} states, replay of the whole log equals the device: {same}')
        if not same:
            sys.exit(1)
        rng = random.Random(seed)
        # Points: every entry from the mark c0 on.
        c0 = next(i for i, e in enumerate(entries) if e[0] & MARK and e[3] == 'c0')
        base = f'{work}/base.img'
        img = f'{work}/crash.img'
        with open(base, 'wb') as f:
            f.truncate(size_mb << 20)
        bf = open(base, 'r+b')
        done = 0          # the last commit that had returned before the point
        counts = {'images': 0, 'old': 0, 'new': 0, 'failed': 0, 'subsets': 0, 'during': 0}
        compacting = False  # between the marks kN and zN: during a compaction
        pending = []      # the writes since the last flush, which a crash may lose
        for k in range(len(entries)):
            e = entries[k]
            if e[0] & MARK:
                if e[3].startswith('c'):
                    done = int(e[3][1:])
                compacting = e[3].startswith('k')
                continue
            pending.append(e)
            if e[0] & FLUSH:
                # A flush makes the writes before it durable; its own data counts as pending until the next.
                apply(bf, pending[:-1], ss)
                pending = [pending[-1]]
            if k <= c0:
                continue
            bf.flush()
            # The whole prefix, and up to two subsets of what is pending.
            kinds = [list(pending)]
            if len(pending) > 1:
                for _ in range(2):
                    kinds.append([p for p in pending if p[0] & FUA or rng.random() < 0.5])
            for i, keep in enumerate(kinds):
                shutil.copyfile(base, img)
                with open(img, 'r+b') as f:
                    apply(f, keep, ss)
                lo = sh('losetup', '--show', '-f', img, capture=True).strip(); loops.append(lo)
                got = None
                if sh('mount', '-t', fstype, lo, mnt, check=False) == 0:
                    mounted.append(mnt)
                    got = sh(prog, 'read', f'{mnt}/store.rdb', capture=True).split()
                    sh('umount', mnt); mounted.remove(mnt)
                sh('losetup', '-d', lo); loops.remove(lo)
                counts['images'] += 1
                if i > 0:
                    counts['subsets'] += 1
                want_old, want_new = states[done], states[min(done + 1, len(states) - 1)]
                if compacting:
                    counts['during'] += 1
                    want_new = want_old
                if got and got[0] == 'STATE' and got[1] == want_old:
                    counts['old'] += 1
                elif got and got[0] == 'STATE' and got[1] == want_new:
                    counts['new'] += 1
                else:
                    counts['failed'] += 1
                    print(f'entry {k} after commit {done}: got {got}')
        bf.close()
        print(f'{fstype}: {counts["images"]} crash images ({counts["subsets"]} with some pending writes dropped): '
              f'{counts["old"]} hold the commit that had returned, {counts["new"]} the next one, '
              f'{counts["failed"]} failed')
        if every:
            print(f'{fstype}: {len(sizes)} compactions, file bytes before and after: '
                  + ', '.join(f'{a} -> {b}' for a, b in sizes)
                  + f'; {counts["during"]} of the images are of points during a compaction')
        if counts['failed']:
            sys.exit(1)
    finally:
        for m in mounted:
            sh('umount', m, check=False)
        if mapped:
            sh('dmsetup', 'remove', name, check=False)
        for lo in loops:
            sh('losetup', '-d', lo, check=False)
        shutil.rmtree(work, ignore_errors=True)
        if loaded:
            sh('modprobe', '-r', 'dm_log_writes', check=False)


if __name__ == '__main__':
    main()
