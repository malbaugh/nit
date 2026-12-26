//! Code that moved: lines taken out in one place and put back in another. It finds a removed block
//! that matches an added block, and runs of three or more identical lines inside larger changes.
//! Small moves, and moves that stay within one change, are left out: those read better as the edit
//! they are.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};

use crate::cols::to_u32;

/// One run of removed lines replaced by a run of added lines. Lines are 1-based.
#[derive(Debug, Clone, Copy)]
pub struct Change {
    pub old_line: u32,
    pub deletions: u32,
    pub new_line: u32,
    pub additions: u32,
}

/// Lines a block must have before its move is worth showing.
const MIN_LINES: u32 = 3;
/// How alike a removed and an added block must be (by their characters) to be one block moved.
const MIN_SIMILARITY: f64 = 0.9;
/// A move must hold at least this much text, in at least this many lines of 2+ characters.
const MIN_CHARS: usize = 15;
const MIN_REAL_LINES: usize = 2;
/// A three-line window seen more often than this among the removed lines is filler (`},` in a
/// large JSON file): matching each copy against every other is quadratic, and none reads as a
/// move.
const MAX_REPEATS: usize = 32;

/// One moved block: its lines (1-based, inclusive) before and after.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Move {
    pub old: (u32, u32),
    pub new: (u32, u32),
}

/// A block's characters but spacing, counted: what two blocks are compared by.
struct Chars {
    counts: HashMap<char, i64>,
    total: i64,
}

impl Chars {
    fn of(lines: &[&str]) -> Self {
        let mut counts = HashMap::new();
        let mut total = 0;
        for c in lines
            .iter()
            .flat_map(|l| l.chars())
            .filter(|c| !c.is_whitespace())
        {
            *counts.entry(c).or_default() += 1;
            total += 1;
        }
        Self { counts, total }
    }

    /// How alike two blocks are: one less the share of their characters the other lacks.
    fn similarity(&self, other: &Self) -> f64 {
        let total = self.total + other.total;
        if total == 0 {
            return 0.0;
        }
        let count = |chars: &Self, c: &char| chars.counts.get(c).copied().unwrap_or(0);
        let differ: i64 = self
            .counts
            .iter()
            .map(|(c, n)| (n - count(other, c)).abs())
            .chain(
                other
                    .counts
                    .iter()
                    .filter(|(c, _)| !self.counts.contains_key(c))
                    .map(|(_, n)| *n),
            )
            .sum();
        #[allow(
            clippy::cast_precision_loss,
            reason = "character counts of a few blocks"
        )]
        let ratio = differ as f64 / total as f64;
        1.0 - ratio
    }

    /// The fewest and most characters a block can have to be more than [`MIN_SIMILARITY`] alike
    /// to this one: each character one has over the other is one that differs. Rounded outward,
    /// so no block that can be is left out.
    fn alike_totals(&self) -> (i64, i64) {
        let differ = 1.0 - MIN_SIMILARITY;
        #[allow(
            clippy::cast_precision_loss,
            clippy::cast_possible_truncation,
            reason = "character counts of blocks, far below 2^52"
        )]
        let range = {
            let total = self.total as f64;
            (
                (total * (1.0 - differ) / (1.0 + differ)).floor() as i64,
                (total * (1.0 + differ) / (1.0 - differ)).ceil() as i64,
            )
        };
        range
    }
}

/// Lines `start..start + count` (1-based).
fn slice<'s>(lines: &[&'s str], start: u32, count: u32) -> Vec<&'s str> {
    lines
        .get(start.saturating_sub(1) as usize..(start + count).saturating_sub(1) as usize)
        .unwrap_or_default()
        .to_vec()
}

/// The moved blocks among a file's changes.
#[must_use]
pub fn moves(old: &str, new: &str, changes: &[Change]) -> Vec<Move> {
    let old_lines: Vec<&str> = old.split('\n').collect();
    let new_lines: Vec<&str> = new.split('\n').collect();
    let (mut found, used) = whole_blocks(&old_lines, &new_lines, changes);
    found.extend(line_runs(&old_lines, &new_lines, changes, &used));
    tidy(found, &old_lines, changes)
}

/// Removed blocks that match an added block, and the changes they use up.
fn whole_blocks(
    old_lines: &[&str],
    new_lines: &[&str],
    changes: &[Change],
) -> (Vec<Move>, HashSet<usize>) {
    let mut found = Vec::new();
    let mut used = HashSet::new();
    // The added blocks by size, each counted once: a removed block is scored only against those
    // of a size it can be alike enough to.
    let mut added: Vec<(usize, Chars)> = changes
        .iter()
        .enumerate()
        .filter(|(_, c)| c.deletions == 0 && c.additions >= MIN_LINES)
        .map(|(j, c)| (j, Chars::of(&slice(new_lines, c.new_line, c.additions))))
        .collect();
    added.sort_by_key(|(j, chars)| (chars.total, *j));
    for (i, c) in changes.iter().enumerate() {
        if c.additions != 0 || c.deletions < MIN_LINES {
            continue;
        }
        let removed = Chars::of(&slice(old_lines, c.old_line, c.deletions));
        let (fewest, most) = removed.alike_totals();
        let from = added.partition_point(|(_, a)| a.total < fewest);
        let to = added.partition_point(|(_, a)| a.total <= most);
        let mut near: Vec<(usize, f64)> = added[from..to]
            .iter()
            .filter(|(j, _)| !used.contains(j))
            .map(|(j, a)| (*j, removed.similarity(a)))
            .collect();
        // In the changes' order: of two scored the same, the later one is taken.
        near.sort_unstable_by_key(|(j, _)| *j);
        let best = near.into_iter().max_by(|x, y| x.1.total_cmp(&y.1));
        let Some((j, _)) = best.filter(|b| b.1 > MIN_SIMILARITY) else {
            continue;
        };
        if let Some(a) = changes.get(j) {
            found.push(Move {
                old: (c.old_line, c.old_line + c.deletions - 1),
                new: (a.new_line, a.new_line + a.additions - 1),
            });
        }
        used.insert(i);
        used.insert(j);
    }
    (found, used)
}

/// Runs of three or more identical lines inside the changes not moved whole, found by
/// three-line windows.
fn line_runs(
    old_lines: &[&str],
    new_lines: &[&str],
    changes: &[Change],
    used: &HashSet<usize>,
) -> Vec<Move> {
    let mut found = Vec::new();
    let key = |lines: &[&str], at: u32| -> Option<String> {
        let w = slice(lines, at, 3);
        (w.len() == 3).then(|| w.iter().map(|l| l.trim()).collect::<Vec<_>>().join("\n"))
    };
    let rest: Vec<(usize, &Change)> = changes
        .iter()
        .enumerate()
        .filter(|(i, _)| !used.contains(i))
        .collect();
    let mut windows: HashMap<String, Vec<u32>> = HashMap::new();
    for (_, c) in &rest {
        for at in c.old_line..(c.old_line + c.deletions).saturating_sub(2) {
            if let Some(k) = key(old_lines, at) {
                windows.entry(k).or_default().push(at);
            }
        }
    }
    windows.retain(|_, at| at.len() <= MAX_REPEATS);
    // Candidate runs: (old start, new start, length), grown while windows keep matching.
    let mut runs: Vec<(u32, u32, u32)> = Vec::new();
    // The run each pair of windows would lengthen, by where its next windows start: looking
    // through every run for it is quadratic in a file of repeated lines.
    let mut growing: HashMap<(u32, u32), usize> = HashMap::new();
    for (_, c) in &rest {
        for at in c.new_line..(c.new_line + c.additions).saturating_sub(2) {
            let Some(k) = key(new_lines, at) else {
                continue;
            };
            for &o in windows.get(&k).into_iter().flatten() {
                let run = growing.remove(&(o, at)).unwrap_or_else(|| {
                    runs.push((o, at, 2));
                    runs.len() - 1
                });
                runs[run].2 += 1;
                growing.insert((o + 1, at + 1), run);
            }
        }
    }
    runs.sort_by_key(|r| Reverse(r.2));
    let (mut old_used, mut new_used) = (HashSet::new(), HashSet::new());
    for (o, n, len) in runs {
        let free = (0..len)
            .take_while(|d| !old_used.contains(&(o + d)) && !new_used.contains(&(n + d)))
            .count();
        let free = to_u32(free);
        if free < MIN_LINES {
            continue;
        }
        for d in 0..free {
            old_used.insert(o + d);
            new_used.insert(n + d);
        }
        found.push(Move {
            old: (o, o + free - 1),
            new: (n, n + free - 1),
        });
    }

    found
}

/// Joins moves that run on with a line or two between, then drops the small ones and those
/// that never leave their change.
fn tidy(mut found: Vec<Move>, old_lines: &[&str], changes: &[Change]) -> Vec<Move> {
    found.sort_by_key(|m| m.old.0);
    let mut joined: Vec<Move> = Vec::new();
    for m in found {
        if let Some(last) = joined.last_mut() {
            let (og, ng) = (
                i64::from(m.old.0) - i64::from(last.old.1) - 1,
                i64::from(m.new.0) - i64::from(last.new.1) - 1,
            );
            if og >= 0 && ng >= 0 && og + ng <= 2 {
                last.old.1 = m.old.1;
                last.new.1 = m.new.1;
                continue;
            }
        }
        joined.push(m);
    }
    let change_of = |old_side: bool, line: u32| {
        changes.iter().position(|c| {
            let (start, count) = if old_side {
                (c.old_line, c.deletions)
            } else {
                (c.new_line, c.additions)
            };
            line >= start && line < start + count
        })
    };
    joined.retain(|m| {
        let text: Vec<&str> = slice(old_lines, m.old.0, m.old.1 - m.old.0 + 1);
        let chars = text.iter().map(|l| l.trim().len()).sum::<usize>();
        let real = text.iter().filter(|l| l.trim().len() >= 2).count();
        chars >= MIN_CHARS
            && real >= MIN_REAL_LINES
            && change_of(true, m.old.0) != change_of(false, m.new.0)
    });
    joined
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_one_repeated_line_stays_linear() {
        // 100,000 copies of one window: each copy matched against every other would be 1e10
        // pairs. Past MAX_REPEATS a window is filler and matches nothing.
        let lines = vec!["  },"; 100_000].join("\n");
        let changes = [Change {
            old_line: 1,
            deletions: 100_000,
            new_line: 1,
            additions: 100_000,
        }];
        assert_eq!(moves(&lines, &lines, &changes), []);
    }

    #[test]
    fn a_block_moved_among_many_is_matched_by_weight_first() {
        // 3,000 removed blocks and 3,000 added, every one a different size: scoring each removed
        // against each added, counting both blocks' characters each time, would be 9e6 counts of
        // blocks up to 3,000 characters long.
        let block = |i: usize| format!("{}\nb\nc", "a".repeat(i + 1));
        let n = 3_000;
        let old: Vec<String> = (0..n).map(block).collect();
        let new: Vec<String> = (0..n).rev().map(block).collect();
        let (old, new) = (old.join("\n"), new.join("\n"));
        let changes: Vec<Change> = (0..n)
            .flat_map(|k| {
                let at = to_u32(3 * k + 1);
                [
                    Change {
                        old_line: at,
                        deletions: 3,
                        new_line: 1,
                        additions: 0,
                    },
                    Change {
                        old_line: 1,
                        deletions: 0,
                        new_line: at,
                        additions: 3,
                    },
                ]
            })
            .collect();
        let (old_lines, new_lines): (Vec<&str>, Vec<&str>) =
            (old.split('\n').collect(), new.split('\n').collect());
        let (found, used) = whole_blocks(&old_lines, &new_lines, &changes);
        assert_eq!(used.len(), 2 * n);
        // The removed block k is the added block n - 1 - k, and each is taken once.
        let last = to_u32(3 * n);
        assert!(found
            .iter()
            .all(|m| m.old.0 + m.new.0 == last - 1 && m.old.1 - m.old.0 == 2));
    }

    #[test]
    fn filler_repeated_many_times_is_not_matched_copy_by_copy() {
        let block = "let first = one();\nlet second = two();\nlet third = three();";
        let filler = vec!["  },"; 200].join("\n");
        let old = format!("{block}\n{filler}\nend");
        let new = format!("start\n{filler}\n{block}");
        let (old, new): (Vec<&str>, Vec<&str>) =
            (old.split('\n').collect(), new.split('\n').collect());
        let changes = [
            Change {
                old_line: 1,
                deletions: 203,
                new_line: 1,
                additions: 201,
            },
            Change {
                old_line: 204,
                deletions: 1,
                new_line: 202,
                additions: 3,
            },
        ];
        assert_eq!(
            line_runs(&old, &new, &changes, &HashSet::new()),
            [Move {
                old: (1, 3),
                new: (202, 204)
            }]
        );
    }
}
