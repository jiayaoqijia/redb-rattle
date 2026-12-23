// Copyright 2026 The redb-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// The benchmark of bench/src/main.rs, with redb 5.0.1 and its in-memory backend.

use redb::backends::InMemoryBackend;
use redb::{CompactionMode, Database, ReadableDatabase, ReadableTable, TableDefinition};
use std::hint::black_box;
use std::time::Instant;

const KEYS: u64 = 2000;
const RUNS: usize = 10;
const T: TableDefinition<&[u8], &[u8]> = TableDefinition::new("bench");

fn key(i: u64) -> [u8; 8] {
    i.wrapping_mul(0x9e3779b97f4a7c15).to_be_bytes()
}

fn main() {
    let mut fill = Vec::new();
    let mut gets = Vec::new();
    let mut small = Vec::new();
    let mut compact = Vec::new();
    for _ in 0..RUNS {
        let t0 = Instant::now();
        let mut db = Database::builder().create_with_backend(InMemoryBackend::new()).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut t = tx.open_table(T).unwrap();
            for i in 0..KEYS {
                t.insert(key(i).as_slice(), [7u8; 16].as_slice()).unwrap();
            }
        }
        tx.commit().unwrap();
        let t1 = Instant::now();
        {
            let rx = db.begin_read().unwrap();
            let t = rx.open_table(T).unwrap();
            for i in 0..KEYS {
                black_box(t.get(key(i).as_slice()).unwrap().map(|g| g.value().to_vec()));
            }
        }
        let t2 = Instant::now();
        for j in 0..100u64 {
            let tx = db.begin_write().unwrap();
            {
                let mut t = tx.open_table(T).unwrap();
                for i in 0..10u64 {
                    t.insert(key(KEYS + j * 10 + i).as_slice(), [9u8; 16].as_slice()).unwrap();
                }
            }
            tx.commit().unwrap();
        }
        let t3 = Instant::now();
        let t4 = Instant::now();
        db.compact(CompactionMode::Balanced).unwrap();
        compact.push((Instant::now() - t4).as_secs_f64() * 1e3);
        fill.push((t1 - t0).as_secs_f64() * 1e6 / KEYS as f64);
        gets.push((t2 - t1).as_secs_f64() * 1e6 / KEYS as f64);
        small.push((t3 - t2).as_secs_f64() * 1e6 / 100.0);
    }
    for v in [&mut fill, &mut gets, &mut small, &mut compact] {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    }
    println!("redb 5.0.1: insert {:.2} us a key (2,000 in one commit), get {:.2} us, commit of 10 keys {:.1} us",
        fill[RUNS / 2], gets[RUNS / 2], small[RUNS / 2]);
    println!("redb 5.0.1: compact {:.2} ms", compact[RUNS / 2]);
}
