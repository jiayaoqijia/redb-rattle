<p align="center">
  <img src="docs/logo.svg" width="112" alt="" />
</p>

<h1 align="center">redb-rattle</h1>

<p align="center">
  <strong>An embedded key-value store in one file, with every function proved to do what its definition says, and a theorem that a crash in a commit leaves the old state or the new one</strong>
  <br />
  After the Rust crate <a href="https://github.com/cberner/redb"><code>redb</code></a>, rewritten in <a href="https://github.com/anthropics/rattle">Rattle</a>: a copy-on-write B-tree, two commit slots with checksums, tables, write and read transactions
</p>

<p align="center">
  <a href="#formal-verification"><img src="https://img.shields.io/badge/proofs-machine--checked-brightgreen" alt="proofs: machine-checked" /></a>
  <img src="https://img.shields.io/badge/unsafe-none-brightgreen" alt="unsafe: none" />
  <img src="https://img.shields.io/badge/axioms-none-brightgreen" alt="axioms: none" />
  <a href="#tests"><img src="https://img.shields.io/badge/tested%20against%20redb%205.0.1-2k%20scripts%2C%20315k%20steps-blue" alt="tested against redb 5.0.1: 2k scripts, 315k steps" /></a>
  <a href="#security"><img src="https://img.shields.io/badge/status-research%2C%20unaudited-orange" alt="status: research, unaudited" /></a>
</p>

<p align="center">
  <a href="https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56"><img src="https://img.shields.io/badge/Rattle-3237c1496-blue?logo=anthropic&amp;logoColor=white" alt="Rattle: 3237c1496" /></a>
  <a href="https://github.com/cberner/redb"><img src="https://img.shields.io/badge/port%20of-redb-dea584?logo=rust&amp;logoColor=white" alt="port of: redb" /></a>
  <img src="https://img.shields.io/badge/platform-x86--64%20Linux-555555?logo=linux&amp;logoColor=white" alt="platform: x86-64 Linux" />
  <a href="#use-it-with-an-ai-model"><img src="https://img.shields.io/badge/AI%20skill-included-d97757?logo=claude&amp;logoColor=white" alt="AI skill: included" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-GPL--3.0-a42e2b?logo=gnu&amp;logoColor=white" alt="license: GPL-3.0" /></a>
</p>

<p align="center">
  <a href="#quickstart">Quickstart</a> &middot;
  <a href="#formal-verification">Formal verification</a> &middot;
  <a href="#crashes">Crashes</a> &middot;
  <a href="#api">API</a> &middot;
  <a href="#tests">Tests</a> &middot;
  <a href="#benchmarks">Benchmarks</a> &middot;
  <a href="#use-it-with-an-ai-model">AI skill</a> &middot;
  <a href="#faq">FAQ</a>
</p>

---

> [!WARNING]
> **This is a research project, and it isn't ready for production.** Rattle is itself a research preview, and
> nobody has audited this code for security. The interface may change without notice.

> [!IMPORTANT]
> **Proved:** every public function of the main use does to the store what its definition says, for every input:
> `insert`, `remove`, `get` and `range` of a table, `open_table`, `begin_write`, `commit`, `abort`, `begin_read`,
> `Database::create` and `open`, and `compact`. Over the definitions: a key reads back what was last written to it and
> no other key changes; the keys stay in order; `range` gives exactly the pairs in the range, in order. `open` on any
> bytes gives an error or a state, and never panics or loops. **A crash in a commit**, at any point of its writes and
> syncs, leaves a file that opens to the old state or the new one, never a mix. This is a clause of `commit`'s own
> contract, over the history of writes and syncs that the code makes, under a model that is [stated exactly](#crashes):
> a sync makes earlier writes durable; each write since the last sync may be absent, whole or torn within its own range;
> and a torn slot is found by its 64-bit FNV-1a checksum, which is assumed not to collide. **`compact`** writes into a
> second storage only the pages that the root reaches, and the store there holds the same map: `mapof` of the copy is
> `mapof` of the store, and its bytes open to it. It writes nothing to the store it copies, so a crash leaves that one
> whole.
> **Tested, not proved:** that the store answers as the crate does: 2,000 random scripts of transactions, with 315,423
> steps, give the same answers as `redb` 5.0.1. That a crash leaves the old or the new state: 1,613,713 crash images of
> 7,329 commits, from cuts of each write and from the storage's history, open as the theorem says. On a real file
> system, ext4 and xfs on Linux, 4,585 crash images replayed from the kernel's record of the disk's writes open to the
> old or the new commit, and the 300 of them during a `compact_file` to the commit before it; see [Crashes of a real
> file system](#crashes-of-a-real-file-system). `FileStorage`'s calls to the operating system, and the rename of
> `compact_file`, which the same test crashes.
> **Own file format:** the crate's format, with its region allocator and its table tree, was too much, so the file
> format is this library's own. Files of the crate do not open here, and the comparison is of behaviour, not bytes.
> **Missing:** savepoints, multimap tables, the reuse of freed pages in place, typed keys and values (`&[u8]` only),
> durability levels, concurrent readers during a write, and more than one writer. See
> [What is missing](#what-is-missing).
> **Limits:** `open` reads the whole file, and pages are never reused, so the file grows with each commit until
> `compact`, which needs room for a second copy while it runs. The storage keeps the history of its writes in memory,
> which the crash clause speaks of, so it holds about twice the file. Slower than the crate at an insert and a get; a
> commit of 10 keys takes less time here, but does less work, see [Benchmarks](#benchmarks).

`redb` is an embedded key-value store in pure Rust. Its idea is a copy-on-write B-tree: a commit writes new pages and
then switches a commit slot in the header to the new root, so that the file always holds a whole commit. This port has
that idea for tables of byte strings, with storage in memory or in a file. These lines of
[`example/src/main.rt`](example/src/main.rt) fill a table, commit it and read it back:

```rust
/// Writes `k = v` in table `t`, and reads `k` back: it gives `v`, and no other key of the table changes.
#[total]
pub fn put_back<S: Storage + Drop>(tx: &mut WriteTransaction<S>, t: &Table, k: &[u8], v: &[u8]) -> Option<Vec<u8>>
    ensures back { result ≡ Some v.now }
    ensures others {
        (j : List ℕ) → same j k.now ≡ false →
          get (tview (tpre t.now) tx.new.2) j ≡ get (tview (tpre t.now) tx.old.2) j
    }
{
    tx.insert(t, k, v);
    tx.get(t, k)
}
```

```rust
    let mut tx = db.begin_write();
    let fruit = tx.open_table(b"fruit");
    let back = put_back(&mut tx, &fruit, b"apple", b"red");
    tx.insert(&fruit, b"banana", b"yellow");
    tx.insert(&fruit, b"cherry", b"dark red");
    let (db, done) = tx.commit();
```

Both contracts of `put_back` are proved from the library's theorems, in
[`example/proofs/Lib.antt`](example/proofs/Lib.antt). The example prints:

```text
put apple, read back Some("red"); commit ok: true
banana = yellow
cherry = dark red
the store is 479 bytes
```

| Claim | Status |
|:--|:--|
| Each public function does to the store what its definition says, for every input | **Proved** |
| A key reads back what was last written to it, and a write changes no other key, of its table or another | **Proved** |
| The keys stay in order, and `range` gives exactly the pairs in the range, in order | **Proved** |
| `open` on any bytes gives an error or a state, with no panic and no endless loop | **Proved** |
| A crash at any point of a commit leaves the old state or the new one, under the model [below](#crashes) | **Proved**, in `commit`'s contract |
| After a commit returns `Ok`, the file opens to the state that it returned | **Proved** |
| No function panics or runs forever, but `FileStorage::open` | **Proved** (`#[total]`) |
| No program built here has undefined behaviour, whatever comes in | **Proved** |
| The store answers as the crate does | **Tested**: 2,000 scripts, 315,423 steps |
| Crash images of each commit open to the old or the new state | **Tested**: 1,613,713 images, at 7,329 commits |
| `FileStorage` does what a file should | **Tested**, the same scripts on files |
| Speed | **Measured**, see [Benchmarks](#benchmarks) |

## Features

- **Tables** of byte strings by name, in one store. A table is the part of the store whose keys start with its
  prefix, so a write to one table changes no other.
- **Write transactions**: `open_table`, `insert`, `remove`, `get` and `range`, then `commit` or `abort`. A write adds
  pages and never changes one, so `abort` drops the new pages and the old root still holds the last commit.
- **Commit** in the crate's way: the new pages after the old ones, a sync, the new slot over the slot not in use, and
  a sync. Each slot has a transaction number, a root, a count of pages and a checksum.
- **Read transactions**: `open_table`, `get` and `range`, over the last commit.
- **Compaction**: `compact` copies the pages that the root reaches into a second storage, renumbered with children
  before their parents, and gives the store there. `compact_file` does it for a store in a file: a new file beside it,
  synced, renamed over the old one, and the folder synced. `size` and `compacted_size` say how much it would give back.
- **Storage** behind a trait with `read_all`, `write` and `sync`, as the crate's `StorageBackend`: `MemStorage` in
  memory and `FileStorage` in a file.
- No `unsafe`, no axioms, no dependencies but Rattle's standard library.

## Quickstart

You need x86-64 Linux with AVX2, gcc, Python 3, Git, Rust 1.90 or later with Cargo (for the crate that this one is
compared with), and [Bazelisk](https://bazel.build/install/bazelisk), installed as `bazel`. Rattle has no package
manager and no binary release, so the first lines build its compiler from source. That takes four to six hours, needs
[rustup](https://rustup.rs) and 32 GiB of memory, and has to be done once. Rattle's
[README](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/README.md#building-from-source)
says more. Then the lines below check every proof, run the example, and compare with the Rust crate, which Cargo
fetches.

```bash
# Rattle, at the commit that this repository is proved with
git clone https://github.com/anthropics/rattle.git
git -C rattle checkout 3237c1496
(cd rattle/antt && rustup target add x86_64-unknown-linux-musl)
(cd rattle/rattle && ./bootstrap.sh)

# This repository, beside it: every proof, then the example
git clone https://github.com/jiayaoqijia/redb-rattle.git
cd redb-rattle
bazel build //...
bazel-bin/example/example

# Scripts of transactions run through redb 5.0.1, then here, in memory with crashes, and in files
mkdir -p build
cargo run --locked --release --manifest-path tests/oracle/Cargo.toml -- 2000 > build/cases.txt
bazel-bin/tests/store_test/store_test build/cases.txt
bazel-bin/tests/store_test/store_test build/cases.txt --file build/files

# The benchmark, here and with the Rust crate
bazel-bin/bench/bench
cargo run --locked --release --manifest-path bench/rust/Cargo.toml
```

The first build also checks the proofs of Rattle's standard library, which takes about a quarter of an hour on 32
cores, and then this repository's own. The file of cases comes to about 16 MB.

### In your own project

Add this to your `MODULE.bazel`, with the real paths:

```starlark
bazel_dep(name = "rattle")
local_path_override(module_name = "rattle", path = "../rattle/rattle")

bazel_dep(name = "redb_rattle")
local_path_override(module_name = "redb_rattle", path = "../redb-rattle")
```

Then put `"@redb_rattle//redb"` in a target's `deps`, beside `"@rattle//library/std"`.

## Formal verification

`bazel build` checks the proof of every contract, and makes no executable if one fails. Each contract is an equation
with a definition in [`redb/specs/Lib.antt`](redb/specs/Lib.antt). The model of a write transaction is its storage,
the state of the last commit, the map that it holds now, whether the store is broken, its pages and its root. This is
the contract of `insert`:

```rust
pub fn insert(&mut self, t: &Table, k: &[u8], v: &[u8]) -> Option<Vec<u8>>
    ensures {
        (result ≡ specs.get (specs.tview (specs.tpre t.now) self.old.2) k.now) ×
        (self.new.2 ≡ specs.put self.old.2 (specs.tpre t.now ++ k.now) v.now) ×
        (self.new.0 ≡ self.old.0) × (self.new.1 ≡ self.old.1) × (self.new.3 ≡ self.old.3)
    }
```

The map is a function of the pages: a type invariant says that the tree at the root holds it, `content pages root`.
So the proof of `insert` is the proof that the code's write into the pages adds pages whose new root holds `put` of
the old map, while the old root still holds the old one. The theorems in [`redb/lemmas`](redb/lemmas) then say what
`put`, `del`, `range` and `tview` mean, pointwise for every key, and [SOUNDNESS.md](SOUNDNESS.md) lists them.

### What is proved

- `get-put`, `get-del`: after a write of one key, it reads back what was written, and no other key changes.
- `sorted-put`, `sorted-del`: the keys stay in order.
- `range-get`, `range-sorted`, `range-bounded`: `range` gives exactly the pairs in the range, in order.
- `tview-get`: a lookup in a table is the lookup of its prefixed key in the store.
- `content-write`, `content-old`: a write adds pages, the new root holds the new map, and the old root the old one.
- `dpages-enc`, `dslot-enc`: the decoders read back what the encoders write.
- `content-copy`, `compact-opens`: the copy of the pages that the root reaches holds the same map, and the compacted
  bytes open to it.
- `commit-crash`, `commit-steps`, `commit-ok`: [below](#crashes).
- `open_bytes` is `#[total]` and gives `opened f`, a function of the bytes: an error or a state for any file.

### What the proofs rest on

The definitions, the contracts, AnTT, Rattle's front end and the machine model, as for every Rattle program, and the
crash model below. [SOUNDNESS.md](SOUNDNESS.md) has the details.

## Crashes

The state of the store is a function of the file's bytes, `opened`, which reads the header, takes the valid slot with
the larger transaction number, decodes the pages it names, and checks that they form a tree. A commit does four
things, in this order: it writes the new pages at the end of the old ones, syncs, writes the new 32-byte slot over the
slot not in use, and syncs.

The `Storage` trait keeps a ghost history, `log`: each `write` appends `Write off bytes`, also one that fails, since
it may have written a part, and each `sync` that succeeds appends `Sync`. A crash image of a history, `image` in
[`redb/specs/Lib.antt`](redb/specs/Lib.antt), is what the events up to the last `Sync` leave, and then each write
after it in order, absent or landed; a landed write puts at its offset any bytes up to its length, so it may be cut
or torn, and every byte outside the ranges written since the last sync is as it was.

`commit` has a clause `crash`, `CrashSafe`: it only appends to the log, and for every prefix of the events that it
appended and every crash image of that prefix, the file opens to the old map or the new one. After `Ok`, every image
of all its events opens to the new state; after `Io`, the file holds the old map or the new one. `commit-steps` in
[`redb/lemmas/Crash.antt`](redb/lemmas/Crash.antt) proves it from `commit-crash`. A commit that leaves out a sync,
writes the slot before the pages or writes over the slot in use does not meet the clause, and the build refuses it;
see [Planted bugs](#planted-bugs).

The model takes for granted:

- **What a sync promises:** when `sync` returns, the bytes written before it are in the file, and stay there.
- **What a crash leaves:** of the writes since the last sync, each is absent, whole or torn, and they land in order.
  A commit makes one write between two syncs, so the order does not matter to it.
- **A torn write stays in its range:** a torn slot write changes nothing outside its 32 bytes, although both slots
  lie in one sector of the disk.
- **A torn slot is found only by its checksum:** the theorem assumes that torn bytes fail the 64-bit FNV-1a checksum
  of the slot. That is an assumption, not a fact: a checksum can collide, and torn bytes that pass it and name a root
  that decodes would open to some other state. The chance is small for one crash, and nothing here makes it zero.
- **The file is there:** `FileStorage::open` syncs the folder of a file that it makes, so that the name stays after a
  crash. That Linux keeps what `fsync` of a file and of its folder promise is tested below, not proved.

**Compaction.** `compact(into)` reads only the store in memory and writes only to `into`: from its start, a header
with slot 0 naming the copied root and slot 1 empty, then the copied pages, and a sync. Its contract, `Compacted`,
says that the new store's state is `cstate` of the old one, with the same map, and that the storage's bytes are those
bytes; the invariant of the new store says that they open to it. So the map before and after is one equation,
`mapof np r ≡ mapof pages root`, proved as `compact-opens` in [`redb/lemmas/Compact.antt`](redb/lemmas/Compact.antt)
from `content-copy`. Nothing of the old storage changes, so a crash during `compact` leaves the old store whole.
Space comes back only this way, and memory too: the new storage's history is one write and one sync, so once the old
store is dropped, the history of its commits goes with it.

For a file, `db.compact_file()` takes the store by value, and works on the path that its `FileStorage` was opened with,
so it can't rename the copy over another file. It writes `path.redb-rattle-compact`, a name that only this library uses,
which `FileStorage::open` makes and whose folder it syncs; lets `compact` write and sync it; closes the old file,
renames the new one over `path`, and syncs the folder. A crash before the rename leaves the old file; after it, the new
one, whole, since it was synced before. That the rename is atomic and that the folder sync keeps it is the operating
system's promise. It is not in the crash model, which has one file, so it is tested, not proved: see [Crashes of a real
file system](#crashes-of-a-real-file-system). `FileStorage::open` removes a `path.redb-rattle-compact` that a crash
left, and no other file. Since the old `Database` is gone after the call, nothing can commit into the old file once it
has lost its name: there is no write transaction during it, either. On an error, open `path` again: it holds the old
store, or, if the error came from the folder sync after the rename, the compacted one. Leave room for the copy beside
the file. Two things to mind: a relative path is looked up again, so don't change the program's folder between `open` and
`compact_file`; and if the path is a symbolic link, the compacted file takes the link's place, and the file that it
pointed to stays as it was.

A failed write or sync makes the store broken: it then refuses commits, and opening the storage again shows which of
the two the file kept. `create` writes a new store into empty storage, or over a start of a new store's bytes, which
is what a crash during its own first write can leave if the write was cut short; other bytes that do not open give
`Corrupted`.

## API

| Rattle | `redb` 5.0.1 |
|:--|:--|
| `Database::create(storage) -> Result<Database<S>, Error>` | `Database::create(path)`, `Builder::create_with_backend` |
| `Database::open(storage) -> Result<Database<S>, Error>` | `Database::open(path)` |
| `db.begin_write() -> WriteTransaction<S>` | `db.begin_write()?` |
| `db.compact(into) -> Result<Database<T>, Error>`, `db.compact_file()`, `db.size()`, `db.compacted_size()` | `db.compact(CompactionMode)?` |
| `tx.open_table(name) -> Table` | `tx.open_table(TableDefinition<&[u8], &[u8]>)?` |
| `tx.insert(&t, k, v) -> Option<Vec<u8>>`, `tx.remove(&t, k)` | `table.insert(k, v)?`, `table.remove(k)?` |
| `tx.get(&t, k)`, `tx.range(&t, lo, &hi)` | `table.get(k)?`, `table.range(lo..hi)?` |
| `tx.commit() -> (Database<S>, Result<(), Error>)`, `tx.abort() -> Database<S>` | `tx.commit()?`, `tx.abort()?` |
| `db.begin_read()`, `rx.open_table(name) -> Result<Table, Error>`, `rx.get`, `rx.range` | `db.begin_read()?`, `rx.open_table(..)?`, `ReadableTable` |
| `trait Storage { read_all, write, sync }` with a ghost `log`, `MemStorage`, `FileStorage` | `StorageBackend`, `InMemoryBackend`, `FileBackend` |
| `Error::{Io, Corrupted, Broken, NoTable, Full}` | `StorageError`, `DatabaseError`, `TableError`, `CommitError` |

`range` takes the start and an `Option` of the end, which is left out of the range; `None` runs to the end of the table.

### What is missing

- Savepoints, multimap tables, and the reuse of freed pages in place: the file grows until `compact`.
- Typed keys and values: both are byte strings, ordered byte by byte, as `&[u8]` in the crate.
- Durability levels: every commit syncs twice.
- Concurrent readers during a write, and more than one writer: `begin_write` takes the store by value.
- Deleting, renaming and listing tables, `len`, `first`, `last`, `retain`, `drain` and the other table methods.
- The crate's file format and repair of a damaged file.

### How it differs

- `insert` and `remove` give an `Option`, not a `Result`: they only change pages in memory, and cannot fail.
- `commit` gives the store back with the result, since the transaction owns it, and a failed write breaks the store.
- A table is created by the first write transaction that opens it, and a read transaction gives `NoTable` before
  that, as the crate gives `TableDoesNotExist`.

## Design

```mermaid
flowchart LR
    prog["<b>your program</b>"] -- "begin_write" --> wt
    subgraph wt ["WriteTransaction"]
        tree["<b>pages</b><br/>old pages, then new ones;<br/>a write adds a path to a new root"]
    end
    wt -- "commit: pages, sync,<br/>slot, sync" --> file
    subgraph file ["file"]
        hdr["<b>header</b><br/>magic, slot 0, slot 1"] --- body["<b>pages</b><br/>leaves and branches"]
    end
    file -- "open: the valid slot<br/>with the larger number" --> db["<b>Database</b>"]
    db -- "begin_read" --> rt["<b>ReadTransaction</b><br/>get, range"]
```

A file starts with 8 bytes of magic and two slots of 32 bytes, then the pages, each with a length and a kind. A leaf
holds up to 16 sorted pairs; a branch holds up to 16 entries of a separator and a child, and a child stands before
its parent. A write of one key copies the path from the root to its leaf, splits a page that grows past 16, and
appends the new pages, so the old root still holds the old tree. `commit` appends the new pages to the file and then
switches the slot not in use to the new root.

## Use it with an AI model

[`skills/redb-rattle`](skills/redb-rattle/SKILL.md) is a skill for Claude Code and other tools that read
[Agent Skills](https://agentskills.io). It tells the model how to add the library to a project, how to use a store,
what each function promises, and which theorems a proof can cite. In Claude Code:

```
/plugin marketplace add jiayaoqijia/redb-rattle
/plugin install redb-rattle@redb-rattle
```

Or copy the folder into your tool's folder of skills:

```bash
cp -r skills/redb-rattle ~/.claude/skills/
```

Then ask for what you need, for example:

> Keep a table of user names to scores in a redb-rattle store, and prove that a function that adds to one score
> leaves every other score as it was.

Rattle's own [two skills](https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/skills)
help with the language and its proofs, so install them too.

## Layout

```
redb/               the store: src, specs, proofs; redb/lemmas has the theorems
example/            the example above
tests/oracle/       runs random scripts of transactions through redb 5.0.1, and writes each step with its answer
tests/store_test/   replays each script here, cuts each commit's writes, and compares
tests/fs_crash/     crashes ext4 or xfs under the store, from the kernel's record of a loop device's writes
bench/              the benchmark, and bench/rust for the crate
evidence/           the planted bugs, and the runs of tests/fs_crash
```

## What it took

Lines, without comments and blank ones: 1,610 of code with its contracts in `redb/src/lib.rt`, 390 of definitions in
`redb/specs`, 2,059 of proofs in `redb/proofs`, and 1,758 of theorems in `redb/lemmas`.

## Tests

The [oracle](tests/oracle/src/main.rs) runs random scripts of transactions through `redb` 5.0.1, with storage in a
temporary file. A script opens three tables, and inserts, removes, gets and ranges over short keys from a small
alphabet, so that keys collide and pages split, with values of up to 300 bytes; it commits or aborts, reads in read
transactions, opens tables that may not exist, and reopens the store. The oracle writes every answer. The
[store test](tests/store_test/src/main.rs) replays each script here and compares every answer. At each commit, it also
cuts the commit's writes: the new pages at each length, with and without garbage after them, the new slot at each
length over the old one, and the slot with one bit changed. Each such file has to open to the state before the commit,
unless the cut slot is the whole new slot, and then to the state after it.

It also checks each commit against the clause `crash` from the storage's own history, knowing nothing of what a commit
writes: for each prefix of the events that the commit added, the writes up to its last sync, and then each write after
it absent, whole, cut at about ten lengths, or torn to random bytes. Each image has to open to the map before or after
the commit, and after all its events to the one after it. Built without its proofs, with each of the four bugs of the
commit's events in [Planted bugs](#planted-bugs), this test fails too. Last, it cuts the first write of `create` at each
length, which has to give a new store again. After every seventh commit it compacts the store, into a new
`MemStorage` or with `compact_file`, checks that the compacted store holds the same map, is no larger and has the size
that `compacted_size` said, opens it again from its bytes, and goes on with the script from there, so that the
oracle's answers check the compacted store too.

On Linux, from a fresh clone:

```
2000 cases, 315423 steps compared, 7329 commits, 1613713 crash images
1047 compactions, 32913243 bytes given back
0 failed
all steps and crash images pass
```

With `--file build/files`, the same scripts run on `FileStorage`, and each reopening opens the file again. A file
`store.rdb.new` of someone else's lies beside the store all along, and has to be as it was after every open and
`compact_file`:

```
2000 cases, 315423 steps compared, 7329 commits, 0 crash images
1047 compactions, 32913243 bytes given back
the file store.rdb.new beside the store is as it was
0 failed
all steps and crash images pass
```

### Crashes of a real file system

[`tests/fs_crash/run.py`](tests/fs_crash/run.py) crashes a real file system under the store. It needs Linux and root,
so it is not in the quickstart. The kernel's `dm-log-writes` target records every write, flush and FUA that reaches a
loop device. A file system is made on it and mounted, and the proved program
[`tests/fs_crash`](tests/fs_crash/src/main.rs) makes a store there with `FileStorage` and commits random transactions;
after each commit returns, the script puts a mark in the record. Replaying the whole record has to give the device's
bytes. Then, at every entry after the store was made, it makes a crash image: all the writes up to that point, and two
more that keep only some of the writes since the last flush, as a disk's volatile cache may lose them (writes with FUA
are kept). Each image is mounted, so that the file system replays its journal, and the proved program opens the store.
It has to hold the commit that had returned last, or the next one:

```
ext4: 751 log entries, 61 states, replay of the whole log equals the device: True
ext4: 1653 crash images (1016 with some pending writes dropped): 1472 hold the commit that had returned, 181 the next one, 0 failed
xfs: 379 log entries, 31 states, replay of the whole log equals the device: True
xfs: 470 crash images (270 with some pending writes dropped): 382 hold the commit that had returned, 88 the next one, 0 failed
```

With a sixth argument, the program also compacts the file with `compact_file` after every that many commits, and
the script marks the record before and after each compaction. A compaction keeps the map, so an image of a point
during one has to hold the commit before it:

```
ext4: 874 log entries, 61 states, replay of the whole log equals the device: True
ext4: 1962 crash images (1212 with some pending writes dropped): 1783 hold the commit that had returned, 179 the next one, 0 failed
ext4: 5 compactions, file bytes before and after: 904273 -> 48294, 1034952 -> 89526, 1251384 -> 126519, 987768 -> 142788, 1256877 -> 161110; 270 of the images are of points during a compaction
xfs: 397 log entries, 31 states, replay of the whole log equals the device: True
xfs: 500 crash images (286 with some pending writes dropped): 414 hold the commit that had returned, 86 the next one, 0 failed
xfs: 2 compactions, file bytes before and after: 867993 -> 45026, 982831 -> 76947; 30 of the images are of points during a compaction
```

After `compact_file` came to take the store by value and to write `path.redb-rattle-compact`, a shorter run of ext4,
30 commits with seed 5 and a compaction every 10, gave 984 images, 126 of them during a compaction, and 0 failed; all
the runs are in [`evidence/fs_crash.txt`](evidence/fs_crash.txt).

The test can fail. With the commit's first sync left out, built without its proofs in a copy of the repository, 889 of
1,549 crash images of ext4 open to neither state. With a `compact_file` that compacts in place, into the file itself
with no new file and no rename, 11 of 859 images of ext4 with compactions fail to open.

```bash
sudo python3 tests/fs_crash/run.py bazel-bin/tests/fs_crash/fs_crash /tmp/redb-fs-crash ext4 60 1
sudo python3 tests/fs_crash/run.py bazel-bin/tests/fs_crash/fs_crash /tmp/redb-fs-crash xfs 30 2
sudo python3 tests/fs_crash/run.py bazel-bin/tests/fs_crash/fs_crash /tmp/redb-fs-crash ext4 60 3 10
sudo python3 tests/fs_crash/run.py bazel-bin/tests/fs_crash/fs_crash /tmp/redb-fs-crash xfs 30 4 10
```

What it can't show: it ran on one Linux kernel, 7.0, over loop devices, so a real disk that tears a sector, or that says
a flush is done before it is, is not covered. Between two flushes it tries the whole prefix and two random subsets of
the writes, not every subset, and it never tears a single write. A write that ext4 or xfs makes durable on its own, such
as the name of a new file after `fsync` of the file, would hide a missing sync of the folder, so it does not show that
the folder sync is needed, only that nothing is lost with it. For compaction, it shows that the file after a crash holds
the commit before the compaction, and not that each sync of `compact_file` is needed: ext4 and xfs may make a renamed
file durable on their own.

### Planted bugs

A contract that is too weak can still be proved. So bugs were planted in the library, one at a time, and the build had
to refuse each with a goal of a contract left open. Of 23 bugs, 18 were refused that way: one in each of `create`
(one that starts at transaction 2, one that writes a new store over any bytes), `open` (one that always gives an
error, one that takes a root past the pages, one that takes a slot whose checksum fails), `begin_write`,
`open_table` (in the mark that both transactions use), `insert`, `remove`, `get`, `range`, `abort`, the read
transaction's `open_table`, and five in `commit`: one that skips a transaction number, and four in the order of its
events, which only the clause `crash` rules out: no sync between the pages and the slot, no sync after the slot, the
slot before the pages, and the new slot over the slot in use. Where a bug changes `commit_events`, its contract was
restated to match, so that only `commit`'s own promise could refuse it. The other five, in the two `open_table`s,
were refused too, but because a step of the hand-written proof was gone, so they are not counted. `begin_read` has no
bug to plant: its body only builds the transaction. Three harmless changes beside them were accepted, one of them
`commit_events` with its four events and its contract restated as a list. Each was checked with
`bazel run //redb:redb.dev -- --only` and the name of its function.

Fifteen more were planted in compaction. Ten were refused with a goal of a contract left open: in `compact`, the next
transaction number in slot 0, slot 1 naming the copy too (refused by the clause `bytes`), the old root instead of the
copied one, the store in slot 1, a broken store, and `Corrupted` for a failed write; in `copy_tree`, a branch that drops
its last child, and children copied with half the depth; and `compacted_size` without the header, and `size` one past
the end. The other five, among them `compact` with no sync of the new storage, were refused too, but because a step of
the hand-written proof was gone, so they are not counted. Of four harmless changes, three were accepted; the fourth, in
`copy_tree`, was refused for that same reason. A `compact_file` that compacts in place, into the file itself with no
rename, is crashed in [Crashes of a real file system](#crashes-of-a-real-file-system).

The four bugs of the commit's events were also built into the store test without its proofs, with `proved = False` in a
copy of the repository, and run on the first 300 scripts. The check from the history failed for each, with 13,354,
12,311, 15,414 and 960 images that open to another state. The cuts of each write, which follow the order that the commit
is meant to have, caught only the last one, with 6,048. [`evidence/plants.tsv`](evidence/plants.tsv) lists each change
and what the checks said.

## Benchmarks

Time per operation, and the lower the better, with storage in memory. `Rust` is `redb` 5.0.1 with its
`InMemoryBackend`, compiled by rustc 1.97 with LTO.

| Operation | This crate | Rust |
|:--|--:|--:|
| Insert a key of 8 bytes and a value of 16, 2,000 in one transaction, with the commit | 6.38 µs | 1.61 µs |
| Get a key in a read transaction | 0.64 µs | 0.32 µs |
| A transaction of 10 inserts and its commit, into a store of 2,000 keys and more | 74.7 µs | 96.5 µs |
| `compact` of the store after that, of 3,000 keys, into a new storage in memory (the crate: in place) | 0.79 ms | 0.69 ms |

After the benchmark, this store's buffer holds 4,536,529 bytes for 3,000 keys: every write appends a new path from the
root to a leaf, and no page is freed until a compaction, which leaves 175,957 bytes: the header and the 3,000 keys'
pages. The crate's `compact`, with `CompactionMode::Balanced`, moves pages to the start of its file and frees the rest,
which is other work than a copy into a second storage. A commit writes its pages and its slot in place, and a sync only
notes itself in the history, so a commit costs about what it writes, and the history keeps a copy of each write.

Each program keeps the median of ten rounds, and each number is the best of three such runs, one of each program
after the other, on an x86-64 Linux machine shared with other work. The crate does more
in the same calls: its file format has a region allocator, a table tree and checksums of pages, and it frees pages.
So the numbers compare the two as a program uses them, not the same work.

## FAQ

### Can I keep data in this?

You can, in a file, under the warning at the top. Mind what is missing: the file grows until you compact it, and
`open` reads all of it.

### Why not the crate's file format?

It has a region allocator, a tree of tables, checksums of each page and repair of damaged files, and proving it would
take far longer than this port had. The idea that makes a commit safe is the same: copy on write, and two slots.

### Is it ready for production?

No. See the warning at the top, and [SECURITY.md](SECURITY.md).

### Can I use it from Rust or C?

Not directly. Rattle builds Rattle programs. A Rust program can keep using `redb`.

### Why is there no CI badge?

Checking the proofs needs a large Linux machine, so there is no CI. The quickstart is what a reviewer runs.

## Security

Please report security problems privately, as [SECURITY.md](SECURITY.md) says, and not in a public issue. RustSec has
no page of advisories for the crate `redb`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License and credits

GPL-3.0-only, see [LICENSE](LICENSE). The crate `redb` is by Christopher Berner, under the Apache License 2.0 or the
MIT license. [THIRD_PARTY.md](THIRD_PARTY.md) lists what this port follows from it. Rattle is by Anthropic.
