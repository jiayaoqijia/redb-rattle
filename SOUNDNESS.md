# What the proofs show

Rattle checks a proof about each program that it builds. This page says what the proofs here claim, what they rest on
and what they leave open. Rattle's own [threat
model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/rattle/docs/THREAT_MODEL.md)
has the details.

## What is proved

**Each public function does to the store what its definition says, for every input.** The definitions are in
[`redb/specs/Lib.antt`](redb/specs/Lib.antt). The store is a sorted list of pairs of byte strings, and a table is the
part of it whose keys start with the table's prefix. Each contract is an equation:

- `WriteTransaction::insert` and `remove` give what the key held, and leave the store as `put` or `del` of the
  prefixed key. `get` gives `get` of the table, and `range` gives `range` of the table. The same holds for
  `ReadTransaction::get` and `range`, over the last commit.
- `open_table` of a write transaction marks the table, and `open_table` of a read transaction gives `NoTable` just if
  no commit marked it.
- `commit` gives `Ok` with the new state, and leaves in the storage the old bytes, the new pages written at the old
  end and the new slot written over the slot not in use; those bytes open to the new state. It gives `Broken`, `Full`
  or `Io` in the cases that `Committing` lists, in the order in which the code finds them. Its clause `crash` says
  what a crash at any point of the commit leaves; see below. `abort` gives back the store as it was.
- `Database::open` gives the state that the storage's bytes open to, or `Corrupted`, or `Io`. `create` does the same,
  and writes a new store when the bytes are a start of a new store's bytes, none included, which is what a crash in
  its own first write can leave if the write was cut short.
- `compact(into)` gives `Ok` with `cstate` of the store's state, which holds the same map, and leaves in `into` the
  header and the copy of the pages that the root reaches, written from its start; those bytes open to the new state.
  It gives `Full` only if the copied pages can't be written, and `Io` only if `into` can fail. It writes nothing to
  the store it copies. `size` gives where the bytes of the store end, and `compacted_size` the end that `compact`
  would give.
- `MemStorage` and `FileStorage` do what the `Storage` trait says of `read_all`, `write` and `sync`, over the bytes
  they hold and the history of their writes and syncs.

**What the definitions do.** [`redb/lemmas`](redb/lemmas) proves, for every map, key and range:

- `get-put`, `get-del` in [`Order.antt`](redb/lemmas/Order.antt): after a write of one key, that key reads back the
  value written, or nothing after a remove, and every other key reads what it read before. `sorted-put` and
  `sorted-del`: the order is kept. `range-get`, `range-sorted`, `range-bounded`: `range` gives exactly the pairs of
  the map whose key is in the range, in order.
- `tview-get` in [`Store.antt`](redb/lemmas/Store.antt): a lookup in a table is a lookup of the prefixed key in the
  store, so a write to one table changes no other.
- `content-write` and `content-old` in [`Write.antt`](redb/lemmas/Write.antt): a write of one key adds pages to the
  tree, and the new root holds the map with that key changed, while the old root still holds the old map.
- `dpages-enc` in [`Codec.antt`](redb/lemmas/Codec.antt), `dslot-enc` in [`Crash.antt`](redb/lemmas/Crash.antt): the
  decoders read back what the encoders write.
- `commit-crash` and `commit-steps` in [`Crash.antt`](redb/lemmas/Crash.antt): the theorem of a crash. See below.
- `content-copy` and `compact-opens` in [`Compact.antt`](redb/lemmas/Compact.antt): the copy of the tree, children
  before parents, holds what the tree held, so `mapof` of the copy is `mapof` of the store; and the compacted bytes,
  whatever follows them, open to the copy.

**`open` on any bytes gives an error or a state.** `open_bytes` is `#[total]`, and its contract is the definition
`opened`, which is a function of the bytes: it never panics and always ends, whatever the file holds.

**The functions never panic, and always end.** Every public function is `#[total]`, but `FileStorage::open` and
`Database::compact_file`, which are `#[partial]`. These two, the methods of `FileStorage` and the six functions that
they call are `#[unconfined]`: they call the operating system, which may fail or not return, and they are named below.

**Every program that Bazel builds here has no undefined behaviour, whatever comes in.** Those are the ones in
`example`, `tests/store_test` and `bench`. None reads or writes out of bounds, or uses freed or uninitialised memory.

- The proof covers a program with every crate below it, and with Rattle's standard library.
- It reaches down to the x86-64 executable.
- No crate here has `unsafe` code, calls foreign code, sets `proved = False`, lists modules as `unproved` or adds an
  axiom.

A program of yours that uses the library needs its own build, and gets its own proof.

## The model of a crash

A commit does four things: it writes the new pages after the end of the old ones, syncs, writes the new 32-byte slot
over the slot not in use, and syncs. A slot holds a transaction number, a root, a count of pages and a 64-bit FNV-1a
checksum of the three. `open` takes the valid slot with the larger transaction number, and reads the pages it names.

**The history.** The `Storage` trait has a ghost `log`, the list of events that the storage did: `Write off bytes`,
appended by each `write`, also by one that fails, since it may have written a part, and `Sync`, appended by each
`sync` that succeeds. `MemStorage` and `FileStorage` keep it as a real list. `commit` does its writes and syncs
through `run_events`, which is proved to append to the log exactly the events it did, in order.

**The crash images** of a history, `image` in [`redb/specs/Lib.antt`](redb/specs/Lib.antt): the bytes that all the
events up to the last `Sync` leave, and then each write after it in order, either absent or landed. A landed write
puts at its offset any bytes up to its length: all of it, a cut part, or bytes torn to anything. Bytes outside the
ranges written since the last sync are unchanged.

**The theorem.** The clause `crash` of `commit`, `CrashSafe`: the commit only appends to the log, and for every
prefix of the events that it appended and every crash image of that prefix, the file opens to the old map or the
new one. After `Ok`, every image of all its events opens to the new state. After `Io`, the same holds for every
prefix of what it did, so the file holds the old map or the new one. `commit-steps` proves it, by cases on how far
the commit got, from `commit-crash`. Since the clause speaks of the log that the code made, a commit that left out a
sync, wrote the slot first or wrote over the slot in use would not meet it: [`evidence/plants.tsv`](evidence/plants.tsv)
lists such bugs, which the build refuses.

The theorem takes this for granted about the disk:

- **What a sync promises.** When `sync` returns, everything written before it is in the file, and stays there.
- **What a crash leaves.** Of the writes since the last sync, each one is absent, whole or torn, and they land in the
  order in which they were made. A commit has only one write between two syncs, so the order does not matter to it.
- **A torn write stays in its range.** A torn slot write changes nothing outside its 32 bytes, although both slots
  lie in one sector of the disk. A disk that writes a whole sector at once, and tears it, could break the slot in use
  too, and the theorem does not cover that.
- **A torn slot is found only by its checksum.** A torn slot is assumed to fail its checksum (`SlotLands` in
  [`redb/specs/Lib.antt`](redb/specs/Lib.antt): the 32 bytes are the old slot, the new slot, or bytes that `dslot`
  rejects). A checksum of 64 bits can collide: torn bytes that pass it and name a page count and root that also
  decode to a tree would open to a state that is neither. Nothing here makes that impossible, only unlikely.
- **The file is where it was.** `FileStorage::open` syncs the folder of a file that it makes. That the operating
  system keeps the name after that, as `fsync` of a folder promises, is assumed.
- **A rename is atomic, and the folder sync keeps it.** `compact_file` writes and syncs `path.redb-rattle-compact`,
  renames it over `path`, the path that its `FileStorage` was opened with, and syncs the folder. The model has one file, so it does not cover the rename: that a crash leaves `path`
  as the old file or the new one, whole, is the operating system's promise, and is tested, not proved.

A failed write or sync makes the store broken, so it takes no more commits, and the program can open the storage
again to see which of the two the file kept.

## What the theorems assume

- **Numbers fit in 64 bits.** A commit with transaction number 2 ^ 64 − 1, or with more pages than that, gives
  `Full`, and the theorems take the bounds that this gives.
- **One writer.** A write transaction owns the store. Two programs that write one file at the same time are not
  modelled.
- **What the operating system does.** `file_open`, `file_write`, `file_sync`, `file_rename` and `file_remove_new` are
  `#[unconfined]`, and so is `compact_file`, which calls them: they call the
  operating system, and their contracts say what a file and `fsync` should do. That they do it is tested, not proved.

## What is not proved

| Question | What there is instead |
|:--|:--|
| Do the definitions say what the crate does? | Random scripts of transactions give the same answers as redb 5.0.1; see the README |
| Does `FileStorage` do what its contract says? | It keeps a copy in memory, and its methods are proved against that copy; the calls to the operating system are tested |
| Does a crash of a real disk leave only what the model allows? | Crash images of ext4 and xfs on Linux, replayed from the kernel's record of a loop device's writes, open to the old or the new commit; see the README |
| Does a crash during `compact_file` leave the old file or the new one? | The same crash images, of compactions on ext4 and xfs, hold the commit before the compaction; see the README |
| Can a torn slot pass its checksum? | Nothing. See above |
| Is it fast? | [Benchmarks](README.md#benchmarks), and nothing is proved |
| Can a program run out of memory or stack? | Nothing. Either one ends the program, and the theorem allows that |

## What the proofs rest on

- **The definitions** in [`redb/specs`](redb/specs).
- **The contracts.** A proof shows that the code does what they say, not that they say what you want.
- **AnTT**, which checks the proofs. It is new.
- **Rattle's front end**, which turns the source into the form that the proofs are about. It isn't proved correct, and
  is known to compile some programs wrongly. Such a program still gets its proof, but of something other than what the
  source says. The tests run a program that was proved, so they would show a wrong result.
- **The definitions**: what that form means, the logic, and the contracts of the standard library.
- **The machine model**: an x86-64-v3 processor and Linux, as Rattle describes them.
- **The build**: Rattle's own executable, Bazel and its caches.

## Known problems

- Rattle is a research preview. Its authors list known holes, such as stale proof caches, and expect more.
- The proofs were checked with commit `3237c1496` of Rattle only, and on one kind of machine.

## Check it yourself

The [quickstart](README.md#quickstart) has the steps. Trust Bazel's exit status: `bazel build //...` ends with 0 only
if every proof was accepted. If any axiom was used, Rattle prints it and lists it in `NAME.verdict.axioms`. There
should be none.
