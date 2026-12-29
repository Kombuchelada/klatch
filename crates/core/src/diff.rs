//! Turns "the list used to be X, now it's Y" into the inserts, moves, updates and removals a
//! Qt list model needs, so the view keeps its scroll position and selections.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq)]
pub enum Op<T> {
    Remove {
        at: usize,
        count: usize,
    },
    Insert {
        at: usize,
        rows: Vec<T>,
    },
    /// Always moves towards the front: `to < from`.
    Move {
        from: usize,
        to: usize,
    },
    Update {
        at: usize,
        row: T,
    },
}

/// Operations that turn `old` into `new` when applied in order. Keys must be unique in each list.
pub fn diff<T: Clone + PartialEq>(old: &[T], new: &[T], key: impl Fn(&T) -> &str) -> Vec<Op<T>> {
    let mut ops = Vec::new();
    let wanted: HashSet<&str> = new.iter().map(&key).collect();
    let before: HashMap<&str, &T> = old.iter().map(|r| (key(r), r)).collect();

    let mut current: Vec<&str> = old.iter().map(&key).collect();
    let mut end = current.len();
    while end > 0 {
        if wanted.contains(current[end - 1]) {
            end -= 1;
            continue;
        }
        let mut start = end - 1;
        while start > 0 && !wanted.contains(current[start - 1]) {
            start -= 1;
        }
        ops.push(Op::Remove {
            at: start,
            count: end - start,
        });
        current.drain(start..end);
        end = start;
    }

    let mut i = 0;
    while i < new.len() {
        let k = key(&new[i]);
        if current.get(i) == Some(&k) {
            i += 1;
        } else if before.contains_key(k) {
            let from = i + current[i..]
                .iter()
                .position(|c| *c == k)
                .expect("kept above");
            current.remove(from);
            current.insert(i, k);
            ops.push(Op::Move { from, to: i });
            i += 1;
        } else {
            let run = new[i..]
                .iter()
                .take_while(|r| !before.contains_key(key(r)))
                .count();
            current.splice(i..i, new[i..i + run].iter().map(&key));
            ops.push(Op::Insert {
                at: i,
                rows: new[i..i + run].to_vec(),
            });
            i += run;
        }
    }

    for (at, row) in new.iter().enumerate() {
        if before.get(key(row)).is_some_and(|b| *b != row) {
            ops.push(Op::Update {
                at,
                row: row.clone(),
            });
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    type Row = (&'static str, i32);

    /// What a list model does with the operations.
    fn apply(rows: &mut Vec<Row>, ops: &[Op<Row>]) {
        for op in ops {
            match op.clone() {
                Op::Remove { at, count } => _ = rows.drain(at..at + count),
                Op::Insert { at, rows: new } => _ = rows.splice(at..at, new),
                Op::Move { from, to } => {
                    assert!(to < from, "Qt rejects a move onto itself");
                    let row = rows.remove(from);
                    rows.insert(to, row);
                }
                Op::Update { at, row } => rows[at] = row,
            }
        }
    }

    #[test]
    fn operations_reproduce_the_new_list_without_disturbing_kept_rows() {
        let cases: &[(&str, &[Row], &[Row], usize)] = &[
            ("unchanged", &[("a", 1), ("b", 1)], &[("a", 1), ("b", 1)], 0),
            (
                "new message at the front",
                &[("a", 1)],
                &[("n", 1), ("a", 1)],
                1,
            ),
            (
                "a page of history at the end",
                &[("a", 1)],
                &[("a", 1), ("x", 1), ("y", 1)],
                1,
            ),
            (
                "chat jumps to the top and changes",
                &[("a", 1), ("b", 1), ("c", 1)],
                &[("c", 2), ("a", 1), ("b", 1)],
                2,
            ),
            (
                "separate removals",
                &[("a", 1), ("b", 1), ("c", 1), ("d", 1)],
                &[("b", 1), ("d", 1)],
                2,
            ),
            (
                "everything replaced",
                &[("a", 1), ("b", 1)],
                &[("x", 1), ("y", 1)],
                2,
            ),
            (
                "mixed",
                &[("a", 1), ("b", 1), ("c", 1), ("d", 1)],
                &[("d", 1), ("n", 1), ("a", 2), ("c", 1)],
                4,
            ),
            ("emptied", &[("a", 1)], &[], 1),
        ];
        for (name, old, new, op_count) in cases {
            let ops = diff(old, new, |r| r.0);
            let mut rows = old.to_vec();
            apply(&mut rows, &ops);
            assert_eq!(rows, *new, "{name}");
            assert_eq!(ops.len(), *op_count, "{name}: {ops:?}");
        }
    }
}
