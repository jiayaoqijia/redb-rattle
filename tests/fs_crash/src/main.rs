// Copyright 2026 The redb-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// The program of tests/fs_crash/run.py, which crashes a real file system under the store.
//
// `fs_crash write FILE SEED`: creates the store in FILE with `FileStorage`, prints `STATE 0 HASH`, and then, for each
// line that it reads, commits one transaction of random inserts and removes and prints `STATE n HASH`. HASH is a
// 64-bit FNV-1a hash of everything that the store holds, table by table. A line `compact` instead compacts the file
// with `compact_file` and prints `COMPACTED n HASH SIZE NEWSIZE`.
//
// `fs_crash read FILE`: prints `NOFILE` if there is no FILE, `ERROR` if it does not open, or else `STATE HASH`.

use redb::{Database, FileStorage, Storage, Table};
use std::io::{BufRead, Write};

const NAMES: [&[u8]; 2] = [b"a", b"b"];

fn hex(bs: &[u8]) -> String {
    let mut s = String::new();
    for b in bs {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// Everything that a store holds, table by table, hashed.
fn hash<S: Storage + Drop>(db: &Database<S>) -> u64 {
    let rx = db.begin_read();
    let mut s = String::new();
    for name in NAMES.iter() {
        match rx.open_table(name) {
            Ok(t) => {
                for (k, v) in rx.range(&t, b"", &None) {
                    s.push_str(&hex(&k));
                    s.push('=');
                    s.push_str(&hex(&v));
                    s.push(',');
                }
                s.push('|');
            }
            Err(_) => s.push_str("none|"),
        }
    }
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn next(seed: &mut u64) -> u64 {
    *seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
    *seed >> 33
}

fn write(path: &str, seed: u64) {
    let mut seed = seed;
    let storage = match FileStorage::open(path) {
        Ok(it) => it,
        Err(_) => panic!("cannot open the file"),
    };
    let mut db = match Database::create(storage) {
        Ok(it) => it,
        Err(_) => panic!("cannot create the store"),
    };
    let out = std::io::stdout();
    println!("STATE 0 {:016x}", hash(&db));
    out.lock().flush().unwrap();
    let mut n = 0u64;
    for line in std::io::stdin().lock().lines() {
        let line = match line {
            Ok(it) => it,
            Err(_) => break,
        };
        if line == "compact" {
            let before = db.size();
            db = match db.compact_file() {
                Ok(it) => it,
                Err(_) => panic!("a compaction failed"),
            };
            println!("COMPACTED {} {:016x} {} {}", n, hash(&db), before, db.size());
            out.lock().flush().unwrap();
            continue;
        }
        n += 1;
        let mut tx = db.begin_write();
        let ops = 1 + next(&mut seed) % 40;
        for _ in 0..ops {
            let t: Table = tx.open_table(NAMES[(next(&mut seed) % 2) as usize]);
            let k = format!("k{:03}", next(&mut seed) % 400).into_bytes();
            if next(&mut seed) % 4 == 0 {
                tx.remove(&t, &k);
            } else {
                let len = (next(&mut seed) % 600) as usize;
                let mut v = Vec::new();
                for i in 0..len {
                    v.push((n as usize + i) as u8);
                }
                tx.insert(&t, &k, &v);
            }
        }
        let (d, r) = tx.commit();
        if r.is_err() {
            panic!("a commit failed");
        }
        db = d;
        println!("STATE {} {:016x}", n, hash(&db));
        out.lock().flush().unwrap();
    }
}

fn read(path: &str) {
    if !std::path::Path::new(path).exists() {
        println!("NOFILE");
        return;
    }
    let storage = match FileStorage::open(path) {
        Ok(it) => it,
        Err(_) => {
            println!("ERROR");
            return;
        }
    };
    match Database::open(storage) {
        Ok(db) => println!("STATE {:016x}", hash(&db)),
        Err(_) => println!("ERROR"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 4 && args[1] == "write" {
        write(&args[2], args[3].parse().unwrap_or(1));
    } else if args.len() >= 3 && args[1] == "read" {
        read(&args[2]);
    } else {
        println!("usage: fs_crash write FILE SEED | fs_crash read FILE");
    }
}
