//! Where a file's changes sit on its new side, and the declarations they fall in.

use nit_core::Symbol;

use crate::patch::{FileDiff, Runs};

/// One change of a file on its new side.
#[derive(Clone, Copy)]
enum Span {
    /// Lines it added, first and last.
    Added(u32, u32),
    /// Lines only removed: the two lines the removal is between.
    Between(u32, u32),
}

pub(super) struct Spans {
    /// In the patch's order.
    each: Vec<Span>,
    added: Runs,
    /// The second line of each [`Span::Between`], in order.
    between: Vec<u32>,
}

impl Spans {
    pub(super) fn of(file: &FileDiff) -> Self {
        let each: Vec<Span> = file
            .changes()
            .map(|c| match c.change.additions {
                0 => Span::Between(c.new_line.saturating_sub(1), c.new_line),
                n => Span::Added(c.new_line, c.new_line + n - 1),
            })
            .collect();
        let mut between: Vec<u32> = (each.iter())
            .filter_map(|s| match *s {
                Span::Between(_, after) => Some(after),
                Span::Added(..) => None,
            })
            .collect();
        between.sort_unstable();
        Self {
            each,
            added: file.added_runs(),
            between,
        }
    }

    /// Whether the change added every line of `symbol`.
    pub(super) fn adds(&self, symbol: &Symbol) -> bool {
        symbol.end_line < symbol.line || self.added.covers(symbol.line, symbol.end_line)
    }

    /// Whether a change sits on any of lines `first..=last`.
    pub(super) fn touch(&self, first: u32, last: u32) -> bool {
        if self.added.overlaps(first, last) {
            return true;
        }
        // A removal between lines `n - 1` and `n` touches the lines when `n` is in
        // `first..=last + 1`.
        let at = self.between.partition_point(|&n| n < first);
        self.between
            .get(at)
            .is_some_and(|&n| n <= last.saturating_add(1))
    }

    /// The declarations the changes sit in, by index: for each change the smallest of
    /// `symbols` that holds it, less the ones the change added whole, in the patch's order.
    pub(super) fn symbols(&self, symbols: &[Symbol]) -> Vec<usize> {
        let mut points = Vec::new();
        for span in &self.each {
            match *span {
                Span::Added(first, last) => points.extend((first..=last).map(|l| (l, l))),
                Span::Between(before, after) => points.push((before, after)),
            }
        }
        let mut seen = vec![false; symbols.len()];
        let mut found = Vec::new();
        for i in innermost(symbols, &points).into_iter().flatten() {
            if !self.adds(&symbols[i]) && !seen[i] {
                seen[i] = true;
                found.push(i);
            }
        }
        found
    }

    /// The declarations the change added whole, by index.
    pub(super) fn added_whole(&self, symbols: &[Symbol]) -> Vec<usize> {
        (0..symbols.len())
            .filter(|&i| self.adds(&symbols[i]))
            .collect()
    }
}

/// For each of `spans` (first and last line), the smallest of `symbols` that holds it, the
/// first of equal size. Spans are taken in order of first line while symbols open as their
/// first line passes, so each asks a tree of the open symbols by last line instead of trying
/// every symbol: `O((S + P) log S)`.
fn innermost(symbols: &[Symbol], spans: &[(u32, u32)]) -> Vec<Option<usize>> {
    let mut ends: Vec<u32> = symbols.iter().map(|s| s.end_line).collect();
    ends.sort_unstable();
    ends.dedup();
    let mut open = MinTree::new(ends.len());
    let mut by_first: Vec<usize> = (0..symbols.len()).collect();
    by_first.sort_unstable_by_key(|&i| symbols[i].line);
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_unstable_by_key(|&q| spans[q].0);
    let (mut out, mut next): (Vec<Option<usize>>, usize) = (vec![None; spans.len()], 0);
    for q in order {
        let (first, last) = spans[q];
        while let Some(&i) = by_first.get(next).filter(|&&i| symbols[i].line <= first) {
            let s = &symbols[i];
            let at = ends.partition_point(|&e| e < s.end_line);
            open.lower(at, (s.end_line.saturating_sub(s.line), i));
            next += 1;
        }
        let from = ends.partition_point(|&e| e < last);
        out[q] = open.least_from(from).map(|(_, i)| i);
    }
    out
}

/// The least `(size, index)` over suffixes of slots, each slot only ever lowered.
struct MinTree {
    size: usize,
    nodes: Vec<Option<(u32, usize)>>,
}

impl MinTree {
    fn new(slots: usize) -> Self {
        let size = slots.next_power_of_two();
        Self {
            size,
            nodes: vec![None; 2 * size],
        }
    }

    fn lower(&mut self, slot: usize, value: (u32, usize)) {
        let mut at = slot + self.size;
        while at > 0 {
            let node = &mut self.nodes[at];
            if node.is_some_and(|held| held <= value) {
                return;
            }
            *node = Some(value);
            at /= 2;
        }
    }

    /// The least value in slots `from..`.
    fn least_from(&self, from: usize) -> Option<(u32, usize)> {
        let (mut lo, mut hi) = (from + self.size, 2 * self.size);
        let mut least: Option<(u32, usize)> = None;
        while lo < hi {
            if lo % 2 == 1 {
                least = least.into_iter().chain(self.nodes[lo]).min();
                lo += 1;
            }
            if hi % 2 == 1 {
                hi -= 1;
                least = least.into_iter().chain(self.nodes[hi]).min();
            }
            lo /= 2;
            hi /= 2;
        }
        least
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::patch;

    fn symbol(line: u32, end_line: u32) -> Symbol {
        Symbol {
            name: format!("s{line}_{end_line}"),
            kind: "function",
            line,
            start_col: 0,
            end_line,
            end_col: 0,
            name_line: line,
            name_col: 0,
            exported: None,
        }
    }

    /// Every symbol tried for every span.
    fn innermost_by_scan(symbols: &[Symbol], spans: &[(u32, u32)]) -> Vec<Option<usize>> {
        spans
            .iter()
            .map(|&(first, last)| {
                (0..symbols.len())
                    .filter(|&i| symbols[i].line <= first && last <= symbols[i].end_line)
                    .min_by_key(|&i| symbols[i].end_line - symbols[i].line)
            })
            .collect()
    }

    #[test]
    fn the_smallest_declaration_holding_a_span_is_the_first_of_its_size() {
        let symbols: Vec<Symbol> = [(1, 20), (2, 9), (3, 5), (3, 5), (6, 9), (12, 18), (12, 30)]
            .into_iter()
            .map(|(a, b)| symbol(a, b))
            .collect();
        let spans: Vec<(u32, u32)> = (0..32)
            .map(|l| (l, l))
            .chain([(4, 7), (11, 12), (2, 9)])
            .collect();
        assert_eq!(
            innermost(&symbols, &spans),
            innermost_by_scan(&symbols, &spans)
        );
        assert_eq!(innermost(&symbols, &[(4, 4)]), [Some(2)]);
    }

    #[test]
    fn a_removal_touches_the_lines_on_either_side() {
        // Line 3 removed: the change sits between new lines 2 and 3; line 6 added.
        let file = &patch::parse(
            "diff --git a/f.ts b/f.ts\n--- a/f.ts\n+++ b/f.ts\n@@ -1,6 +1,6 @@\n a\n b\n-c\n d\n e\n+f\n g\n",
        )[0];
        let spans = Spans::of(file);
        assert!(spans.touch(1, 2) && spans.touch(3, 4) && spans.touch(5, 5));
        assert!(!spans.touch(1, 1) && !spans.touch(4, 4) && !spans.touch(6, 9));
        assert!(spans.adds(&symbol(5, 5)) && !spans.adds(&symbol(4, 5)));
    }

    #[test]
    fn a_large_added_file_is_matched_to_its_declarations_in_one_sweep() {
        // 100,000 added lines in 50,000 two-line declarations: every symbol tried for every
        // line would be 5e9 checks.
        const LINES: u32 = 100_000;
        let mut text =
            format!("diff --git a/f.ts b/f.ts\n--- a/f.ts\n+++ b/f.ts\n@@ -0,0 +1,{LINES} @@\n");
        for _ in 0..LINES {
            text.push_str("+x\n");
        }
        let file = &patch::parse(&text)[0];
        let symbols: Vec<Symbol> = (0..LINES / 2)
            .map(|i| symbol(2 * i + 1, 2 * i + 2))
            .collect();
        let spans = Spans::of(file);
        // All added whole: none is a changed declaration.
        assert_eq!(spans.symbols(&symbols), [] as [usize; 0]);
        assert_eq!(spans.added_whole(&symbols).len(), symbols.len());
        let points: Vec<(u32, u32)> = (1..=LINES).map(|l| (l, l)).collect();
        let found = innermost(&symbols, &points);
        assert!(found.iter().enumerate().all(|(l, i)| *i == Some(l / 2)));
    }
}
