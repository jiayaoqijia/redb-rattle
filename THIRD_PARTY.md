# Third-party sources

What is new here is under the [GNU General Public License, version 3](LICENSE). This page lists what comes from
elsewhere, and whose terms still hold for it.

## The Rust crate `redb`

Copyright 2021 Christopher Berner, under the [Apache License 2.0](licenses/redb/LICENSE-APACHE) or
the [MIT license](licenses/redb/LICENSE-MIT), at your choice.

| Files | Follow |
|:--|:--|
| `redb/src/lib.rt` | The interface of version 5.0.1: `Database::create`, `open`, `begin_write`, `begin_read`, `WriteTransaction` with `open_table`, `insert`, `remove`, `get`, `range`, `commit` and `abort`, `Database::compact`, `ReadTransaction` with `open_table`, `get` and `range`, and `StorageBackend` as `Storage`. The idea of the crate's commit: a copy-on-write B-tree, and two commit slots in the header, each with a checksum |
| `redb/specs/Lib.antt` | The same, as definitions |

The code is new in every file, and so is the file format, which is not the crate's. The parts listed as missing in
the README are left out. `tests/oracle` and `bench/rust` depend on the crate, and `cargo` downloads it. No copy of it
is in this repository.

## FNV-1a

The checksum of a commit slot is the 64-bit FNV-1a hash of Glenn Fowler, Landon Curt Noll and Phong Vo, which is in
the public domain. No text of it is copied here.

No package of another port is copied into this repository: it builds with `rattle` beside it and nothing else.
