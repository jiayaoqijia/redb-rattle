---
name: redb-rattle
description: "Use redb-rattle, an embedded key-value store in one file for Rattle, after the redb crate: a copy-on-write B-tree with two commit slots, every function proved to do what its definition says, and a theorem that a crash in a commit leaves the old state or the new one. Use when Rattle code (.rt files) keeps tables of byte strings in a file or in memory (Database, begin_write, open_table, insert, remove, get, range, commit, abort, begin_read), ports Rust code that uses the `redb` crate, or when a proof has to say what a store holds after a write or a crash."
license: GPL-3.0-only
---

# redb-rattle

A store of tables of byte strings, in one file or in memory, after `redb` 5.0.1. Writes go to a copy-on-write B-tree;
a commit writes the new pages after the old ones, syncs, writes a new commit slot over the slot not in use, and syncs
again. Every public function has a contract that says what it does to what the store holds, and `redb/lemmas` has the
theorems: lookups after writes, ranges, the file format, and crashes. The file format is this library's own, not the
crate's. There are no savepoints, multimap tables, compaction or typed keys, and one writer at a time.

## Set up

Rattle builds on x86-64 Linux only. On another system, work in a Linux machine that has a built checkout of
[Rattle](https://github.com/anthropics/rattle). This library is proved with Rattle's commit `3237c1496`.

1. Look for a checkout of `redb-rattle`. If there is none, clone `https://github.com/jiayaoqijia/redb-rattle.git`
   beside the project.
2. Add this to the project's `MODULE.bazel`, with the real paths. Every module has to use the same `rattle`.

   ```starlark
   bazel_dep(name = "rattle")
   local_path_override(module_name = "rattle", path = "../rattle/rattle")

   bazel_dep(name = "redb_rattle")
   local_path_override(module_name = "redb_rattle", path = "../redb-rattle")
   ```

3. Add `"@redb_rattle//redb"` to the `deps` of the target in `BUILD.bazel`, beside `"@rattle//library/std"`.

[`example`](../../example) fills a table in memory, commits and reads it back, and has a function whose proof cites
the theorems. Copy from it, since every build of the library checks it.

## Use a store

```rattle
use redb::{Database, FileStorage, MemStorage, Table};

let db = Database::create(MemStorage::new())?;          // or FileStorage::open("data.rdb")?
let mut tx = db.begin_write();                          // owns the store until commit or abort
let t = tx.open_table(b"fruit");                        // creates the table if it is not there
let old = tx.insert(&t, b"apple", b"red");              // Option<Vec<u8>>: what the key held
tx.remove(&t, b"pear");
let (db, done) = tx.commit();                           // done: Result<(), Error>
let rx = db.begin_read();
let t = rx.open_table(b"fruit")?;                       // Error::NoTable if no write opened it
let v = rx.get(&t, b"apple");
let pairs = rx.range(&t, b"a", &Some(b"c".to_vec()));   // keys from "a", before "c", in order
```

- `begin_write` takes the store by value, and `commit` and `abort` give it back, so a read waits for the write.
- `insert`, `remove`, `get` and `range` never fail. `commit` fails with `Io` when the storage fails, after which the
  store is broken: it gives `Broken` to later commits, and holds the last commit. Open the storage again to see which
  state the file kept. `Full` means the transaction numbers ran out.
- Keys and values are byte strings, ordered byte by byte with a prefix first, as `&[u8]` in the crate.
- `db.compact(MemStorage::new())` gives a store with the same map in a second storage, with only the pages that the
  root reaches; `db.compact_file()` does it for a store in a file, by a new file `PATH.redb-rattle-compact` renamed
  over the old one. It takes `db` by value; after an error, open the path again. `db.size()` and
  `db.compacted_size()` say how much it would give back.

## What the contracts say

The model of a store is `(storage, state, map, broken)`, and of a write transaction the same with its pages and root.
`map` is the whole store as a sorted list of pairs; a table is a view of it, `tview (tpre name) map`. Import from
`Rattle.redb.specs` and `Rattle.redb.specs.Lemmas.*`:

| Fact | Where |
|:--|:--|
| A table's lookup is the store's lookup of the prefixed key: `get (tview p m) k ≡ get m (p ++ k)` | `Store.tview-get` |
| After `put` or `del`, one key changes: `get-put`, `get-del` | `Order` |
| What the tree holds after a write: `content-write`, and the old root still holds the old map: `content-old` | `Write` |
| A crash at any point of a commit leaves the old map or the new one, and after the last sync the new state: `commit`'s clause `crash`, from `commit-steps` and `commit-crash` | `Crash` |
| The bytes that a commit leaves open to the new state: `commit-ok` | `Crash` |
| Decoders read back what the encoders write: `dpages-enc`, `dslot-enc` | `Codec`, `Crash` |
| A compaction keeps the map, `mapof np r ≡ mapof pages root`, and its bytes open to it: `compact-opens`, from `content-copy` | `Compact` |

`put_back` in the example is a whole proof: `insert` then `get` of the same key gives the value, and every other key
keeps its value.

## Limits

- `open` reads and checks the whole file, so it takes time and memory in its size.
- Pages are never freed or reused in place: every write adds pages, and the file grows with each commit until
  `compact`, which needs room for a second copy while it runs. That a crash during the rename of `compact_file`
  leaves the old file or the new one is tested, not proved.
- One writer. A write transaction owns the store, so reads happen between write transactions.
- The crash clause speaks of the storage's ghost `log` of writes and syncs. It assumes what a sync promises, that a
  torn write stays in its range, and that a torn slot fails its 64-bit FNV-1a checksum; see SOUNDNESS.
- The storage keeps that history in memory, about as large as the file. `MemStorage::contents` gives the bytes.
- `create` starts again over a start of a new store's bytes, as a crash in its first write can leave them.
