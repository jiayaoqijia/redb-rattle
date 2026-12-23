// Copyright 2026 The redb-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// The benchmark, with storage in memory: one write transaction inserts 2,000 keys and commits; a read transaction
// gets each of them; then 100 write transactions each insert 10 keys and commit. bench/rust does the same with the
// Rust crate and its in-memory backend. Then the store is compacted into a new storage in memory, with its size before
// and after.

use redb::{Database, MemStorage};
use std::hint::black_box;
use std::time::Instant;

const KEYS: u64 = 2000;
const RUNS: usize = 10;

fn key(i: u64) -> [u8; 8] {
    i.wrapping_mul(0x9e3779b97f4a7c15).to_be_bytes()
}

fn main() {
    let mut fill = Vec::new();
    let mut gets = Vec::new();
    let mut small = Vec::new();
    let mut size = 0;
    let mut compact = Vec::new();
    let mut after = 0;
    for _ in 0..RUNS {
        let t0 = Instant::now();
        let db = match Database::create(MemStorage::new()) {
            Ok(db) => db,
            Err(_) => panic!("create"),
        };
        let mut tx = db.begin_write();
        let t = tx.open_table(b"bench");
        for i in 0..KEYS {
            tx.insert(&t, &key(i), &[7u8; 16]);
        }
        let (db, r) = tx.commit();
        assert!(r.is_ok());
        let t1 = Instant::now();
        let rx = db.begin_read();
        let rt = rx.open_table(b"bench").ok().expect("table");
        for i in 0..KEYS {
            black_box(rx.get(&rt, &key(i)));
        }
        drop(rx);
        let t2 = Instant::now();
        let mut db = db;
        for j in 0..100u64 {
            let mut tx = db.begin_write();
            let t = tx.open_table(b"bench");
            for i in 0..10u64 {
                tx.insert(&t, &key(KEYS + j * 10 + i), &[9u8; 16]);
            }
            let (d, r) = tx.commit();
            assert!(r.is_ok());
            db = d;
        }
        let t3 = Instant::now();
        size = db.storage().contents().len();
        let t4 = Instant::now();
        let db2 = match db.compact(MemStorage::new()) {
            Ok(it) => it,
            Err(_) => panic!("compact"),
        };
        compact.push((Instant::now() - t4).as_secs_f64() * 1e3);
        after = db2.storage().contents().len();
        fill.push((t1 - t0).as_secs_f64() * 1e6 / KEYS as f64);
        gets.push((t2 - t1).as_secs_f64() * 1e6 / KEYS as f64);
        small.push((t3 - t2).as_secs_f64() * 1e6 / 100.0);
    }
    for v in [&mut fill, &mut gets, &mut small, &mut compact] {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    }
    println!("redb-rattle: insert {:.2} us a key (2,000 in one commit), get {:.2} us, commit of 10 keys {:.1} us; file {} bytes",
        fill[RUNS / 2], gets[RUNS / 2], small[RUNS / 2], size);
    println!("redb-rattle: compact {:.2} ms, file {} bytes before and {} after", compact[RUNS / 2], size, after);
}
