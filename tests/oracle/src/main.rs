// Copyright 2026 The redb-rattle Authors
// SPDX-License-Identifier: GPL-3.0-only

// Runs random scripts of transactions through redb 5.0.1 and writes each step with the crate's answer, one step to a
// line, for tests/store_test to replay. Byte strings are in hex, "." for an empty one, "-" for none.
//
//   case N            a new script, on a new empty store
//   W                 begin a write transaction
//   I t k v old       insert k = v in table t; old is what it held
//   D t k old         remove k from table t
//   G t k v           get k in table t, in the write transaction
//   R t lo hi n k v.. the pairs of table t from lo, before hi ("*" for none), in order
//   C | A             commit or abort
//   B | E             begin or end a read transaction
//   RT t yes|no       whether table t is there, in the read transaction
//   RG t k v | RR ..  get or range in the read transaction (only for a table that is there)
//   O                 close the store and open it again
//   end
//
// Usage: oracle CASES [SEED] > cases.txt. Tables are named "a", "b" and "tab".

use redb::{Database, ReadableDatabase, ReadableTable, TableDefinition, TableError};
use std::fs;
use std::io::{BufWriter, Write};
use std::ops::Bound;

const NAMES: [&str; 3] = ["a", "b", "tab"];
const DEFS: [TableDefinition<&[u8], &[u8]>; 3] =
    [TableDefinition::new("a"), TableDefinition::new("b"), TableDefinition::new("tab")];

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn hex(b: &[u8]) -> String {
    if b.is_empty() {
        return ".".to_string();
    }
    b.iter().map(|x| format!("{:02x}", x)).collect()
}

fn opt(o: Option<Vec<u8>>) -> String {
    match o {
        Some(v) => hex(&v),
        None => "-".to_string(),
    }
}

fn key(r: &mut Rng, wide: bool) -> Vec<u8> {
    let alphabet: [u8; 5] = [0, 1, 2, 3, 255];
    let len = r.below(if wide { 5 } else { 3 }) as usize;
    (0..len).map(|_| alphabet[r.below(5) as usize]).collect()
}

fn value(r: &mut Rng) -> Vec<u8> {
    let big = r.below(20) == 0;
    let len = r.below(if big { 300 } else { 6 }) as usize;
    (0..len).map(|_| r.below(256) as u8).collect()
}

fn bounds(r: &mut Rng, wide: bool) -> (Vec<u8>, Option<Vec<u8>>) {
    let a = key(r, wide);
    if r.below(4) == 0 {
        return (a, None);
    }
    let b = key(r, wide);
    if a <= b { (a, Some(b)) } else { (b, Some(a)) }
}

fn pairs<'a>(it: impl Iterator<Item = Result<(redb::AccessGuard<'a, &'static [u8]>, redb::AccessGuard<'a, &'static [u8]>), redb::StorageError>>) -> String {
    let mut out = Vec::new();
    for x in it {
        let (k, v) = x.unwrap();
        out.push(format!("{} {}", hex(k.value()), hex(v.value())));
    }
    let mut s = format!("{}", out.len());
    for p in out {
        s.push(' ');
        s.push_str(&p);
    }
    s
}

fn range_of(lo: &[u8], hi: &Option<Vec<u8>>) -> (Bound<&'static [u8]>, Bound<&'static [u8]>) {
    let lo: &'static [u8] = Box::leak(lo.to_vec().into_boxed_slice());
    match hi {
        Some(h) => {
            let h: &'static [u8] = Box::leak(h.clone().into_boxed_slice());
            (Bound::Included(lo), Bound::Excluded(h))
        }
        None => (Bound::Included(lo), Bound::Unbounded),
    }
}

fn hi_text(hi: &Option<Vec<u8>>) -> String {
    match hi {
        Some(h) => hex(h),
        None => "*".to_string(),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let cases: u64 = args.get(1).map(|s| s.parse().unwrap()).unwrap_or(100);
    let seed: u64 = args.get(2).map(|s| s.parse().unwrap()).unwrap_or(88);
    let dir = std::env::temp_dir().join(format!("redb-oracle-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("store.redb");
    let stdout = std::io::stdout();
    let mut w = BufWriter::new(stdout.lock());
    let mut r = Rng(seed.wrapping_mul(0x9e3779b97f4a7c15) | 1);
    for case in 0..cases {
        let _ = fs::remove_file(&path);
        let mut db = Database::create(&path).unwrap();
        writeln!(w, "case {}", case).unwrap();
        let wide = r.below(2) == 0;
        let txns = 1 + r.below(12);
        for _ in 0..txns {
            match r.below(10) {
                0 => {
                    drop(db);
                    db = Database::create(&path).unwrap();
                    writeln!(w, "O").unwrap();
                }
                1 | 2 => {
                    let tx = db.begin_read().unwrap();
                    writeln!(w, "B").unwrap();
                    for _ in 0..1 + r.below(6) {
                        let t = r.below(3) as usize;
                        match tx.open_table(DEFS[t]) {
                            Err(TableError::TableDoesNotExist(_)) => writeln!(w, "RT {} no", t).unwrap(),
                            Err(e) => panic!("{}", e),
                            Ok(table) => {
                                writeln!(w, "RT {} yes", t).unwrap();
                                if r.below(2) == 0 {
                                    let k = key(&mut r, wide);
                                    let v = table.get(k.as_slice()).unwrap().map(|g| g.value().to_vec());
                                    writeln!(w, "RG {} {} {}", t, hex(&k), opt(v)).unwrap();
                                } else {
                                    let (lo, hi) = bounds(&mut r, wide);
                                    let s = pairs(table.range(range_of(&lo, &hi)).unwrap());
                                    writeln!(w, "RR {} {} {} {}", t, hex(&lo), hi_text(&hi), s).unwrap();
                                }
                            }
                        }
                    }
                    writeln!(w, "E").unwrap();
                }
                _ => {
                    let tx = db.begin_write().unwrap();
                    writeln!(w, "W").unwrap();
                    let many = r.below(4) == 0;
                    let ops = r.below(if many { 200 } else { 20 });
                    for _ in 0..ops {
                        let t = r.below(3) as usize;
                        let mut table = tx.open_table(DEFS[t]).unwrap();
                        match r.below(10) {
                            0..=4 => {
                                let k = key(&mut r, wide);
                                let v = value(&mut r);
                                let old = table.insert(k.as_slice(), v.as_slice()).unwrap().map(|g| g.value().to_vec());
                                writeln!(w, "I {} {} {} {}", t, hex(&k), hex(&v), opt(old)).unwrap();
                            }
                            5 | 6 => {
                                let k = key(&mut r, wide);
                                let old = table.remove(k.as_slice()).unwrap().map(|g| g.value().to_vec());
                                writeln!(w, "D {} {} {}", t, hex(&k), opt(old)).unwrap();
                            }
                            7 => {
                                let k = key(&mut r, wide);
                                let v = table.get(k.as_slice()).unwrap().map(|g| g.value().to_vec());
                                writeln!(w, "G {} {} {}", t, hex(&k), opt(v)).unwrap();
                            }
                            _ => {
                                let (lo, hi) = bounds(&mut r, wide);
                                let s = pairs(table.range(range_of(&lo, &hi)).unwrap());
                                writeln!(w, "R {} {} {} {}", t, hex(&lo), hi_text(&hi), s).unwrap();
                            }
                        }
                    }
                    if r.below(5) == 0 {
                        tx.abort().unwrap();
                        writeln!(w, "A").unwrap();
                    } else {
                        tx.commit().unwrap();
                        writeln!(w, "C").unwrap();
                    }
                }
            }
        }
        writeln!(w, "end").unwrap();
        drop(db);
    }
    let _ = fs::remove_dir_all(&dir);
    let _ = NAMES;
}
