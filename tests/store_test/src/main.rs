// Copyright 2026 The redb-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// Replays the file named on the command line, which tests/oracle wrote with redb 5.0.1, through this library's store,
// and compares every answer. The first lines of tests/oracle/src/main.rs say how to read it.
//
// At every commit it also cuts the commit's writes: the pages written at each length, with and without bytes of
// garbage after them, and the new slot written over the old one at each length, and with one byte changed. Each such
// file has to open to the state before the commit, and the whole slot to the state after it.
//
// It also checks the crash images of each commit from the storage's own history of writes and syncs, as the clause
// `crash` of `commit` states them, and cuts the first write of `create` at each length.
//
// With `--file DIR` it uses storage in files in DIR instead of storage in memory, and opens the file again at `O`.

use redb::{Database, Error, Event, FileStorage, MemStorage, Storage, Table, WriteTransaction};

fn words(line: &[u8]) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = Vec::new();
    let mut word: Vec<u8> = Vec::new();
    for &c in line {
        if c == b' ' {
            if !word.is_empty() {
                out.push(word);
                word = Vec::new();
            }
        } else {
            word.push(c);
        }
    }
    if !word.is_empty() {
        out.push(word);
    }
    out
}

fn nibble(c: u8) -> u8 {
    if c >= b'a' { c - b'a' + 10 } else { c - b'0' }
}

fn unhex(w: &[u8]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    if w == b"." {
        return out;
    }
    let mut i = 0;
    while i + 1 < w.len() {
        out.push(16 * nibble(w[i]) + nibble(w[i + 1]));
        i += 2;
    }
    out
}

fn hex(b: &[u8]) -> String {
    if b.is_empty() {
        return ".".to_string();
    }
    let digits = b"0123456789abcdef";
    let mut s = String::new();
    for &x in b {
        s.push(digits[(x >> 4) as usize] as char);
        s.push(digits[(x & 15) as usize] as char);
    }
    s
}

fn opt(o: &Option<Vec<u8>>) -> String {
    match o {
        Some(v) => hex(v),
        None => "-".to_string(),
    }
}

fn pairs(ps: &[(Vec<u8>, Vec<u8>)]) -> String {
    let mut s = format!("{}", ps.len());
    for (k, v) in ps {
        s.push(' ');
        s.push_str(&hex(k));
        s.push(' ');
        s.push_str(&hex(v));
    }
    s
}

const NAMES: [&[u8]; 3] = [b"a", b"b", b"tab"];

fn table_no(w: &[u8]) -> usize {
    (w[0] - b'0') as usize
}

fn hi_of(w: &[u8]) -> Option<Vec<u8>> {
    if w == b"*" { None } else { Some(unhex(w)) }
}

/// Everything that a store holds, table by table, as text.
fn dump<S: Storage + Drop>(db: &Database<S>) -> String {
    let rx = db.begin_read();
    let mut s = String::new();
    for name in NAMES.iter() {
        match rx.open_table(name) {
            Ok(t) => {
                s.push_str(&pairs(&rx.range(&t, b"", &None)));
                s.push('|');
            }
            Err(_) => s.push_str("none|"),
        }
    }
    s
}

fn dump_bytes(bytes: &[u8]) -> Option<String> {
    match Database::open(MemStorage::from_bytes(bytes)) {
        Ok(db) => Some(dump(&db)),
        Err(_) => None,
    }
}

struct Counts {
    steps: u64,
    images: u64,
    failed: u64,
    compactions: u64,
    saved: u64,
}

/// Cuts the writes of one commit, from the bytes before it to the bytes after it.
fn crashes(before: &[u8], after: &[u8], c: &mut Counts, seed: &mut u64) {
    let old = dump_bytes(before);
    let new = dump_bytes(after);
    if old.is_none() || new.is_none() {
        c.failed += 1;
        println!("a store that does not open, before or after a commit");
        return;
    }
    let end = before.len();
    let pages = &after[end..];
    let mut check = |img: &[u8], want: &Option<String>, what: &str, c: &mut Counts| {
        c.images += 1;
        if dump_bytes(img) != *want {
            c.failed += 1;
            println!("crash image {} opens to another state: {} bytes", what, img.len());
        }
    };
    let step = if pages.len() <= 64 { 1 } else { pages.len() / 64 };
    let mut i = 0;
    while i <= pages.len() {
        let mut img = before.to_vec();
        img.extend_from_slice(&pages[..i]);
        check(&img, &old, "with pages cut", c);
        *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        img.push((*seed >> 33) as u8);
        img.push((*seed >> 41) as u8);
        check(&img, &old, "with pages cut and garbage", c);
        i += step;
    }
    let mut base = before.to_vec();
    base.extend_from_slice(pages);
    let slot = if after[8..40] != before[8..40] { 8 } else { 40 };
    // A slot cut after `j` bytes is the new slot when the bytes after the cut are the same in both; otherwise it is
    // torn, and has to fail its checksum.
    for j in 0..=32 {
        let mut img = base.clone();
        img[slot..slot + j].copy_from_slice(&after[slot..slot + j]);
        let whole = img[slot..slot + 32] == after[slot..slot + 32];
        check(&img, if whole { &new } else { &old }, "with the slot cut", c);
    }
    for j in 0..32 {
        let mut img = after.to_vec();
        img[slot + j] ^= 1 << (j % 8);
        check(&img, &old, "with a byte of the slot changed", c);
    }
}

/// An event of the history: a write at an offset, or `None` for a sync.
type Ev = Option<(u64, Vec<u8>)>;

fn history_of(s: &MemStorage) -> Vec<Ev> {
    let mut out: Vec<Ev> = Vec::new();
    for e in s.history() {
        match e {
            Event::Write(off, bs) => out.push(Some((*off, bs.clone()))),
            Event::Sync => out.push(None),
        }
    }
    out
}

fn put_at(img: &mut Vec<u8>, off: usize, bs: &[u8]) {
    if img.len() < off + bs.len() {
        img.resize(off + bs.len(), 0);
    }
    img[off..off + bs.len()].copy_from_slice(bs);
}

/// The ways one write may land in a crash: not at all, whole, cut at some lengths, or torn to other bytes.
fn landings(bs: &[u8], seed: &mut u64) -> Vec<Option<Vec<u8>>> {
    let mut out: Vec<Option<Vec<u8>>> = vec![None, Some(bs.to_vec())];
    let n = bs.len();
    let step = if n <= 8 { 1 } else { n / 8 };
    let mut j = 0;
    while j < n {
        out.push(Some(bs[..j].to_vec()));
        j += step;
    }
    if n > 1 {
        out.push(Some(bs[..n - 1].to_vec()));
    }
    for _ in 0..2 {
        let mut t = bs.to_vec();
        for b in t.iter_mut() {
            *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *b = (*seed >> 33) as u8;
        }
        out.push(Some(t));
    }
    out
}

/// Checks the crash images of the events that one commit added to the history, from the bytes before it, as the clause
/// `crash` of `commit` states them: for each prefix of the events, the writes up to its last sync, then each write after
/// that landed in one of the ways above. Each image has to open to the map before the commit or the one after it, and
/// after all the events of a commit that gave `Ok`, to the one after it. The test knows nothing of what a commit writes.
fn log_crashes(before: &[u8], evs: &[Ev], ok: bool, old: &Option<String>, new: &Option<String>, c: &mut Counts,
               seed: &mut u64) {
    for k in 0..=evs.len() {
        let mut base = before.to_vec();
        let mut pending: Vec<(usize, Vec<u8>)> = Vec::new();
        for e in &evs[..k] {
            match e {
                Some((off, bs)) => pending.push((*off as usize, bs.clone())),
                None => {
                    for (off, bs) in &pending {
                        put_at(&mut base, *off, bs);
                    }
                    pending.clear();
                }
            }
        }
        let mut imgs: Vec<Vec<u8>> = vec![base];
        for (off, bs) in &pending {
            let ways = landings(bs, seed);
            let mut next: Vec<Vec<u8>> = Vec::new();
            for img in &imgs {
                for w in &ways {
                    let mut i2 = img.clone();
                    if let Some(t) = w {
                        put_at(&mut i2, *off, t);
                    }
                    next.push(i2);
                }
            }
            imgs = next;
        }
        for img in &imgs {
            c.images += 1;
            let got = dump_bytes(img);
            let fine = if ok && k == evs.len() { got == *new } else { got == *old || got == *new };
            if !fine {
                c.failed += 1;
                println!("a crash image of the history, after {} of {} events, opens to another state", k, evs.len());
            }
        }
    }
}

enum Phase<S: Storage + Drop> {
    Idle(Database<S>),
    Writing(WriteTransaction<S>),
    Gone,
}

fn bytes_of_mem(s: &MemStorage) -> Vec<u8> {
    s.contents()
}

/// Cuts the first write of `create`: a start of a new store's bytes has to give a new store again, and other bytes
/// that do not open have to give `Corrupted`.
fn first_write(c: &mut Counts) {
    let fresh = match Database::create(MemStorage::new()) {
        Ok(db) => bytes_of_mem(&db.into_storage()),
        Err(_) => panic!("create failed"),
    };
    for i in 0..=fresh.len() {
        c.images += 1;
        let again = match Database::create(MemStorage::from_bytes(&fresh[..i])) {
            Ok(db) => bytes_of_mem(&db.into_storage()) == fresh,
            Err(_) => false,
        };
        if !again {
            c.failed += 1;
            println!("create over {} bytes of a new store does not start again", i);
        }
        if i > 0 {
            let mut img = fresh[..i].to_vec();
            img[i - 1] ^= 0x80;
            c.images += 1;
            let opens = dump_bytes(&img).is_some();
            let fine = match Database::create(MemStorage::from_bytes(&img)) {
                Ok(_) => opens,
                Err(Error::Corrupted) => !opens,
                Err(_) => false,
            };
            if !fine {
                c.failed += 1;
                println!("create over {} bytes of other bytes does not give Corrupted", i);
            }
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let path = args.get(1).expect("a file of cases").clone();
    let dir = if args.len() > 3 && args[2] == "--file" { Some(args[3].clone()) } else { None };
    let data = std::fs::read(path).expect("readable cases");
    let mut lines: Vec<&[u8]> = Vec::new();
    for line in data.split(|&c| c == b'\n') {
        if !line.is_empty() {
            lines.push(line);
        }
    }
    let mut c = Counts { steps: 0, images: 0, failed: 0, compactions: 0, saved: 0 };
    let mut cases = 0u64;
    let mut commits = 0u64;
    let mut seed = 88u64;
    let mut beside: Option<String> = None;
    match dir {
        None => {
            first_write(&mut c);
            let mut ph: Phase<MemStorage> = Phase::Gone;
            for line in &lines {
                let w = words(line);
                run(&w, &mut ph, &mut c, &mut cases, &mut commits, &mut seed, &|| MemStorage::new(), &|db| {
                    let bytes = bytes_of_mem(&db.into_storage());
                    MemStorage::from_bytes(&bytes)
                }, &|s: &MemStorage| Some(bytes_of_mem(s)), &|s: &MemStorage| Some(history_of(s)),
                &|db: Database<MemStorage>| db.compact(MemStorage::new()).ok().expect("a compaction"));
            }
        }
        Some(d) => {
            std::fs::create_dir_all(&d).expect("a folder for the files");
            let file = format!("{}/store.rdb", d);
            // A file of someone else's beside the store, with a name that looks like a leftover: open and
            // compact_file have to leave it as it is.
            let other = format!("{}/store.rdb.new", d);
            std::fs::write(&other, b"not the store's").expect("a file beside the store");
            beside = Some(other.clone());
            let mut ph: Phase<FileStorage> = Phase::Gone;
            for line in &lines {
                let w = words(line);
                let f2 = file.clone();
                let f3 = file.clone();
                run(&w, &mut ph, &mut c, &mut cases, &mut commits, &mut seed, &move || {
                    let _ = std::fs::remove_file(&f2);
                    FileStorage::open(&f2).ok().expect("a file")
                }, &move |db| {
                    drop(db);
                    FileStorage::open(&f3).ok().expect("the file again")
                }, &|_s: &FileStorage| None, &|_s: &FileStorage| None,
                &|db: Database<FileStorage>| db.compact_file().ok().expect("a compaction of the file"));
            }
        }
    }
    println!("{} cases, {} steps compared, {} commits, {} crash images", cases, c.steps, commits, c.images);
    println!("{} compactions, {} bytes given back", c.compactions, c.saved);
    if let Some(other) = &beside {
        match std::fs::read(other) {
            Ok(b) if b == b"not the store's" => println!("the file store.rdb.new beside the store is as it was"),
            _ => {
                c.failed += 1;
                println!("the file store.rdb.new beside the store is gone or changed");
            }
        }
    }
    println!("{} failed", c.failed);
    if c.failed == 0 {
        println!("all steps and crash images pass");
    }
}

fn run<S: Storage + Drop>(
    w: &[Vec<u8>],
    ph: &mut Phase<S>,
    c: &mut Counts,
    cases: &mut u64,
    commits: &mut u64,
    seed: &mut u64,
    fresh: &dyn Fn() -> S,
    reopen: &dyn Fn(Database<S>) -> S,
    bytes: &dyn Fn(&S) -> Option<Vec<u8>>,
    history: &dyn Fn(&S) -> Option<Vec<Ev>>,
    compact: &dyn Fn(Database<S>) -> Database<S>,
) {
    let op = w[0].as_slice();
    let mut want: Option<String> = None;
    let mut got = String::new();
    let cur = std::mem::replace(ph, Phase::Gone);
    let next = match (op, cur) {
        (b"case", _) => {
            *cases += 1;
            match Database::create(fresh()) {
                Ok(db) => Phase::Idle(db),
                Err(_) => panic!("create failed"),
            }
        }
        (b"end", _) => Phase::Gone,
        (b"O", Phase::Idle(db)) => match Database::open(reopen(db)) {
            Ok(db) => Phase::Idle(db),
            Err(_) => panic!("open again failed"),
        },
        (b"W", Phase::Idle(db)) => Phase::Writing(db.begin_write()),
        (b"A", Phase::Writing(tx)) => Phase::Idle(tx.abort()),
        (b"C", Phase::Writing(tx)) => {
            let before = bytes(tx.storage());
            let n0 = history(tx.storage()).map(|h| h.len());
            let (db, r) = tx.commit();
            *commits += 1;
            if r.is_err() {
                c.failed += 1;
                println!("a commit failed");
            }
            if let (Some(b), Some(a), Some(n0), Some(h)) = (before, bytes(db.storage()), n0, history(db.storage())) {
                let (old, new) = (dump_bytes(&b), dump_bytes(&a));
                log_crashes(&b, &h[n0..], r.is_ok(), &old, &new, c, seed);
                crashes(&b, &a, c, seed);
            }
            if *commits % 7 == 0 {
                // A compaction: the same map, no more bytes, and it opens again to the same map. Later steps go on
                // from it.
                let d0 = dump(&db);
                let (size0, want) = (db.size(), db.compacted_size());
                let db2 = compact(db);
                c.compactions += 1;
                c.saved += size0 - db2.size();
                if dump(&db2) != d0 || db2.size() > size0 || db2.size() != want {
                    c.failed += 1;
                    println!("a compaction changed the store");
                }
                match Database::open(reopen(db2)) {
                    Ok(db3) => {
                        if dump(&db3) != d0 {
                            c.failed += 1;
                            println!("a compacted store opens to another map");
                        }
                        Phase::Idle(db3)
                    }
                    Err(_) => panic!("a compacted store does not open"),
                }
            } else {
                Phase::Idle(db)
            }
        }
        (b"I", Phase::Writing(mut tx)) => {
            let t = tx.open_table(NAMES[table_no(&w[1])]);
            let old = tx.insert(&t, &unhex(&w[2]), &unhex(&w[3]));
            want = Some(String::from_utf8_lossy(&w[4]).to_string());
            got = opt(&old);
            Phase::Writing(tx)
        }
        (b"D", Phase::Writing(mut tx)) => {
            let t = tx.open_table(NAMES[table_no(&w[1])]);
            let old = tx.remove(&t, &unhex(&w[2]));
            want = Some(String::from_utf8_lossy(&w[3]).to_string());
            got = opt(&old);
            Phase::Writing(tx)
        }
        (b"G", Phase::Writing(mut tx)) => {
            let t = tx.open_table(NAMES[table_no(&w[1])]);
            want = Some(String::from_utf8_lossy(&w[3]).to_string());
            got = opt(&tx.get(&t, &unhex(&w[2])));
            Phase::Writing(tx)
        }
        (b"R", Phase::Writing(mut tx)) => {
            let t = tx.open_table(NAMES[table_no(&w[1])]);
            let ps = tx.range(&t, &unhex(&w[2]), &hi_of(&w[3]));
            want = Some(rest(w, 4));
            got = pairs(&ps);
            Phase::Writing(tx)
        }
        (b"B", p) => p,
        (b"E", p) => p,
        (b"RT", Phase::Idle(db)) => {
            want = Some(String::from_utf8_lossy(&w[2]).to_string());
            got = match db.begin_read().open_table(NAMES[table_no(&w[1])]) {
                Ok(_) => "yes".to_string(),
                Err(Error::NoTable) => "no".to_string(),
                Err(_) => "error".to_string(),
            };
            Phase::Idle(db)
        }
        (b"RG", Phase::Idle(db)) => {
            let rx = db.begin_read();
            let t = Table::new(NAMES[table_no(&w[1])]);
            want = Some(String::from_utf8_lossy(&w[3]).to_string());
            got = opt(&rx.get(&t, &unhex(&w[2])));
            drop(rx);
            Phase::Idle(db)
        }
        (b"RR", Phase::Idle(db)) => {
            let rx = db.begin_read();
            let t = Table::new(NAMES[table_no(&w[1])]);
            want = Some(rest(w, 4));
            got = pairs(&rx.range(&t, &unhex(&w[2]), &hi_of(&w[3])));
            drop(rx);
            Phase::Idle(db)
        }
        (o, _) => panic!("a step out of place: {}", String::from_utf8_lossy(o)),
    };
    *ph = next;
    if let Some(wanted) = want {
        c.steps += 1;
        if wanted != got {
            c.failed += 1;
            let line: Vec<String> = w.iter().map(|x| String::from_utf8_lossy(x).to_string()).collect();
            println!("case {} step {}: wanted {}, got {}", *cases - 1, line.join(" "), wanted, got);
        }
    }
}

fn rest(w: &[Vec<u8>], from: usize) -> String {
    let parts: Vec<String> = w[from..].iter().map(|x| String::from_utf8_lossy(x).to_string()).collect();
    parts.join(" ")
}
