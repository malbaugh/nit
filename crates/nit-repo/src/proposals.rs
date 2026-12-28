//! Results for a conflict worked out from its three texts: what is wrong with a result
//! ([`check`]), what a rule resolves each conflict to ([`wand`]), and whether a file looks made by
//! a tool ([`remade`]).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use nit_core::{Chunk, Format, Lang, Proposal};
use serde::Serialize;

use super::{categories, git};
use nit_app::types::FileCategory;

/// What is wrong with a result, as code can tell.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(
    any(test, feature = "testing"),
    derive(ts_rs::TS),
    ts(rename = "ConflictChecks")
)]
pub struct Checks {
    /// The first line that does not parse, when both sides did.
    pub syntax: Option<u32>,
    /// Names the result declares more often in one scope than either side did.
    pub duplicates: Vec<String>,
}

/// How often each name is declared in each scope: (the holder's name, the name, its kind).
fn declared(source: &str, lang: Lang) -> HashMap<(String, String, &'static str), usize> {
    let symbols = nit_core::analyze(source, lang).map_or_default(|a| a.definitions);
    let mut counts = HashMap::new();
    for (i, symbol) in symbols.iter().enumerate() {
        // Ordered outer before inner: the nearest one before it that holds it.
        let holder = symbols.iter().take(i).rev().find(|o| {
            (o.line, o.end_line) != (symbol.line, symbol.end_line)
                && o.line <= symbol.line
                && symbol.end_line <= o.end_line
        });
        let scope = holder.map_or_default(|h| h.name.clone());
        *counts
            .entry((scope, symbol.name.clone(), symbol.kind))
            .or_default() += 1;
    }
    counts
}

/// Checks `result` against the `sides` it was made from, in `lang`.
pub(crate) fn check_text(lang: Lang, sides: &[&str], result: &str) -> Checks {
    Sides::read(lang, sides).check(result)
}

/// The two sides a result is checked against, read once: a file's results are many.
struct Sides {
    lang: Lang,
    /// Whether both parse: a result that doesn't is the result's fault only then.
    parse: bool,
    declared: Vec<HashMap<(String, String, &'static str), usize>>,
}

impl Sides {
    fn read(lang: Lang, sides: &[&str]) -> Self {
        let parses = |source: &&str| matches!(nit_core::syntax_error(source, lang), Ok(None));
        Self {
            lang,
            parse: sides.iter().all(parses),
            declared: sides.iter().map(|s| declared(s, lang)).collect(),
        }
    }

    fn check(&self, result: &str) -> Checks {
        let syntax = self
            .parse
            .then(|| nit_core::syntax_error(result, self.lang).ok().flatten())
            .flatten();
        let mut duplicates: Vec<String> = declared(result, self.lang)
            .into_iter()
            .filter(|(key, count)| {
                let had = |b: &HashMap<_, usize>| b.get(key).copied().unwrap_or(0);
                *count > 1 && self.declared.iter().all(|b| had(b) < *count)
            })
            .map(|((_, name, _), _)| name)
            .collect();
        duplicates.sort();
        Checks { syntax, duplicates }
    }
}

/// The rules the wand may use. One joins this list when its results on real merges
/// (`measure_the_wand_on_a_repositorys_merges`) match what people committed.
pub(crate) const RULES: &[&str] = &["same", "reformat", "apart", "entries"];

/// How a file's past merges went, where both sides had changed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct Remade {
    /// The merges looked at: the last few that changed the file on both sides.
    pub merges: usize,
    /// How many of them committed lines that neither side nor their base had.
    pub novel: usize,
}

/// Kept by the repository, the path and HEAD: history behind HEAD doesn't change.
static REMADE: LazyLock<moka::future::Cache<(PathBuf, String, String), Option<Remade>>> =
    LazyLock::new(|| moka::future::Cache::new(512));

/// Drops the merge histories kept in memory, for memory pressure.
pub fn clear_cache() {
    REMADE.invalidate_all();
}

/// The merges looked at, at most; a file needs this many of them to be said anything about.
const MOST_MERGES: &str = "12";
const FEWEST_MERGES: usize = 5;

/// Whether `path` looks made by a tool, from its own history: in at least four of five of its
/// last merges the committed file had lines that were in neither side, so merging its text
/// has not been what produced it. `None` when its history doesn't say that. A guess for the
/// reader to confirm, never acted on by itself.
pub async fn remade(root: &Path, path: &str) -> Option<Remade> {
    let key = (root.to_owned(), path.to_owned(), git::head(root).await);
    let (root, path) = (root.to_owned(), path.to_owned());
    let look = async move {
        // With a path, git lists a merge only when the file differs from both its parents.
        let args = [
            "log",
            "--merges",
            "-n",
            MOST_MERGES,
            "--format=%H",
            "--",
            &path,
        ];
        let merges = git::out(&root, args).await;
        let mut seen = Remade {
            merges: 0,
            novel: 0,
        };
        for merge in merges.lines() {
            let (ours, theirs) = (format!("{merge}^1"), format!("{merge}^2"));
            let base = git::out(&root, ["merge-base", &ours, &theirs]).await;
            let base = base.lines().next().map(str::to_owned);
            let (root, path, merge) = (root.clone(), path.clone(), merge.to_owned());
            // Four files read from git's store and compared: off the threads that answer
            // requests, which a large file would hold.
            let novel = tokio::task::spawn_blocking(move || {
                let read = |rev: &str| {
                    let blob = git::blob(&root, &format!("{rev}:{path}"));
                    blob.and_then(|bytes| String::from_utf8(bytes).ok())
                };
                let (ours, theirs, done) = (read(&ours)?, read(&theirs)?, read(&merge)?);
                let base = base.as_deref().and_then(read).unwrap_or_default();
                let sides = base.lines().chain(ours.lines()).chain(theirs.lines());
                let known: std::collections::HashSet<&str> = sides.collect();
                let new = |line: &str| !line.trim().is_empty() && !known.contains(line);
                Some(done.lines().any(new))
            });
            let Some(novel) = novel.await.ok().flatten() else {
                continue;
            };
            seen.merges += 1;
            seen.novel += usize::from(novel);
        }
        (seen.merges >= FEWEST_MERGES && seen.novel * 5 >= seen.merges * 4).then_some(seen)
    };
    REMADE.get_with(key, look).await
}

/// Whether a file a tool writes is one to make again. A gettext catalog is not: a tool
/// extracts its messages, but people write its translations, so it is merged by message.
#[must_use]
pub fn made_again(path: &str) -> bool {
    Format::from_path(path) != Some(Format::Po)
}

/// The file with every conflict as ours, but for conflict `n` as `text`.
fn with(chunks: &[Chunk], n: usize, text: &str) -> String {
    let mut at = 0;
    let parts = chunks.iter().map(|chunk| match chunk {
        Chunk::Same(same) => same.as_str(),
        Chunk::Conflict { ours, .. } => {
            at += 1;
            if at - 1 == n {
                text
            } else {
                ours.as_str()
            }
        }
    });
    parts.collect()
}

/// For each conflict of `chunks`, in order, what a rule resolves it to. A rule's result counts
/// only when all three versions parse and the file with it in place still does and declares
/// nothing twice. A file nit reads as entries (JSON, Markdown) is merged by key instead; any
/// other file without a grammar has no rules.
#[must_use]
pub(crate) fn wand(
    path: &str,
    [base, ours, theirs]: [&str; 3],
    chunks: &[Chunk],
    rules: &[&str],
) -> Vec<Option<Proposal>> {
    let conflicts = chunks
        .iter()
        .filter(|c| matches!(c, Chunk::Conflict { .. }));
    let none = || conflicts.clone().map(|_| None).collect();
    // A file a tool writes is made again, never merged: no rule has a say in it.
    if categories::category_by_path(path) == Some(FileCategory::Generated) && made_again(path) {
        return none();
    }
    let Some(lang) = Lang::from_path(path) else {
        return by_entries(path, [base, ours, theirs], chunks, rules).unwrap_or_else(none);
    };
    let parses = |source: &str| matches!(nit_core::syntax_error(source, lang), Ok(None));
    if !parses(base) || !parses(&with(chunks, usize::MAX, "")) {
        return none();
    }
    let sides = Sides::read(lang, &[ours, theirs]);
    if !sides.parse {
        return none();
    }
    conflicts
        .enumerate()
        .map(|(n, chunk)| {
            let Chunk::Conflict {
                base: b,
                ours: o,
                theirs: t,
                ..
            } = chunk
            else {
                return None;
            };
            nit_core::propose(b, o, t, lang)
                .filter(|p| rules.contains(&p.rule))
                .filter(|p| sides.check(&with(chunks, n, &p.text)) == Checks::default())
        })
        .collect()
}

/// [`wand`] for a file of entries: each conflict that is whole entries on every side, merged
/// by key. Counts only when the file with it in place is still a file of its format.
fn by_entries(
    path: &str,
    texts: [&str; 3],
    chunks: &[Chunk],
    rules: &[&str],
) -> Option<Vec<Option<Proposal>>> {
    let format = Format::from_path(path).filter(|_| rules.contains(&"entries"))?;
    if texts.iter().any(|t| format.broken(t)) || format.broken(&with(chunks, usize::MAX, "")) {
        return None;
    }
    let [base, ours, theirs] = texts.map(|t| format.entries(t).ok());
    let files = [&base?, &ours?, &theirs?];
    let conflicts = chunks.iter().filter_map(|chunk| match chunk {
        Chunk::Conflict {
            base,
            ours,
            theirs,
            lines,
        } => Some(([base.as_str(), ours, theirs], *lines)),
        Chunk::Same(_) => None,
    });
    let proposals = conflicts.enumerate().map(|(n, (texts, lines))| {
        let text = nit_core::merge_entries(format, files, lines, texts)?;
        (!format.broken(&with(chunks, n, &text))).then_some(Proposal {
            rule: "entries",
            text,
        })
    });
    Some(proposals.collect())
}

#[cfg(test)]
mod tests {
    use std::fmt::Write as _;
    use std::process::Command;

    use super::*;
    use crate::git::tests::git_succeeds as git;
    use nit_core::merge3;

    #[tokio::test]
    async fn a_file_whose_merges_are_never_its_two_sides_looks_made_by_a_tool() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        assert!(git(root, &["init", "-q", "-b", "main"]));
        write("made.json", "0\n");
        write("notes.txt", "start\n");
        git(root, &["add", "-A"]);
        git(root, &["commit", "-qm", "base"]);
        // Five merges, both sides changing both files each time. The first file is written
        // anew in every merge; the second is always both sides' lines.
        let mut notes = String::from("start\n");
        for n in 1..=5 {
            git(root, &["checkout", "-qb", &format!("side{n}")]);
            write("made.json", &format!("side {n}\n"));
            write("notes.txt", &format!("{notes}side {n}\n"));
            git(root, &["commit", "-qam", "side"]);
            git(root, &["checkout", "-q", "main"]);
            write("made.json", &format!("main {n}\n"));
            write("notes.txt", &format!("{notes}main {n}\n"));
            git(root, &["commit", "-qam", "main"]);
            assert!(!git(root, &["merge", "-q", &format!("side{n}")]));
            notes = format!("{notes}main {n}\nside {n}\n");
            write("made.json", &format!("made again {n}\n"));
            write("notes.txt", &notes);
            git(root, &["commit", "-qam", "merge"]);
        }
        let made = Remade {
            merges: 5,
            novel: 5,
        };
        assert_eq!(remade(root, "made.json").await, Some(made));
        assert_eq!(remade(root, "notes.txt").await, None);
        // Too few merges say nothing.
        assert_eq!(remade(root, "absent.json").await, None);
    }

    /// The grammar nit reads SQL with cannot parse a PL/pgSQL loop, so it could not say these
    /// versions are sound. PostgreSQL's parser can, and the rules follow.
    #[test]
    fn a_sql_file_with_a_plpgsql_body_gets_rules() {
        let body = "CREATE FUNCTION f() RETURNS INT LANGUAGE plpgsql AS $$\nDECLARE\n  r RECORD;\nBEGIN\n  FOR r IN SELECT * FROM t LOOP\n    RETURN 1;\n  END LOOP;\n  RETURN 0;\nEND;\n$$;\n";
        let file = |table: &str| format!("{table}\n{body}");
        let base = file("CREATE TABLE t (id INT, n INT);");
        // One side laid the table out again; the other changed a type.
        let ours = file("CREATE TABLE t (\n  id INT,\n  n INT\n);");
        let theirs = file("CREATE TABLE t (id INT, n BIGINT);");
        let chunks = merge3(&base, &ours, &theirs);
        let rules = wand("migrations/1.sql", [&base, &ours, &theirs], &chunks, RULES);
        let rules: Vec<_> = rules
            .iter()
            .flatten()
            .map(|p| (p.rule, p.text.as_str()))
            .collect();
        assert_eq!(
            rules,
            [("reformat", "CREATE TABLE t (id INT, n BIGINT);\n")]
        );
    }

    /// What the merge's author left between the lines around a conflict, when those lines can
    /// be found once in the committed file.
    fn committed_for<'a>(committed: &'a str, chunks: &[Chunk], at: usize) -> Option<&'a str> {
        let edge = |chunk: Option<&Chunk>, last: bool| match chunk {
            None => Some(String::new()),
            Some(Chunk::Same(text)) => {
                let lines: Vec<&str> = text.split_inclusive('\n').collect();
                let take = lines.len().min(3);
                let kept = if last {
                    &lines[lines.len() - take..]
                } else {
                    &lines[..take]
                };
                Some(kept.concat())
            }
            Some(Chunk::Conflict { .. }) => None,
        };
        let before = edge(at.checked_sub(1).and_then(|i| chunks.get(i)), true)?;
        let after = edge(chunks.get(at + 1), false)?;
        let start = if before.is_empty() {
            0
        } else {
            let mut found = committed.match_indices(&before);
            let (first, more) = (found.next()?, found.next());
            more.is_none().then_some(first.0 + before.len())?
        };
        let rest = committed.get(start..)?;
        let end = if after.is_empty() {
            rest.len()
        } else {
            rest.find(&after)?
        };
        rest.get(..end)
    }

    /// Whether a rule's `text` is what was committed: the `region` between the lines around the
    /// conflict, space aside. Entries match when the committed `file` has each of their lines,
    /// wherever: files of entries get sorted, and a comma after a pair depends on what follows.
    fn same(rule: &str, region: &str, file: &str, text: &str) -> bool {
        let spaceless = |text: &str| text.split_whitespace().collect::<String>();
        let lines = |text: &str| -> Vec<String> {
            let bare = |l: &str| spaceless(l).trim_end_matches(',').to_owned();
            text.lines().map(bare).filter(|l| !l.is_empty()).collect()
        };
        let has: std::collections::HashSet<String> = lines(file).into_iter().collect();
        spaceless(region) == spaceless(text)
            || (rule == "entries" && lines(text).iter().all(|l| has.contains(l)))
    }

    /// What the rules did on some merges. A row is: applied, matched, did not match, could not
    /// tell.
    #[derive(Default)]
    struct Tally {
        conflicted: usize,
        conflicts: usize,
        readable: usize,
        by_rule: std::collections::BTreeMap<&'static str, [usize; 4]>,
        /// By rule and file name: a file made by a command shows here as misses.
        by_file: std::collections::BTreeMap<String, [usize; 4]>,
        /// The results that did not match, when they are asked for.
        missed: String,
    }

    impl Tally {
        fn add(mut self, other: Self) -> Self {
            self.conflicted += other.conflicted;
            self.conflicts += other.conflicts;
            self.readable += other.readable;
            for (rule, row) in other.by_rule {
                let mine = self.by_rule.entry(rule).or_default();
                (0..4).for_each(|i| mine[i] += row[i]);
            }
            for (file, row) in other.by_file {
                let mine = self.by_file.entry(file).or_default();
                (0..4).for_each(|i| mine[i] += row[i]);
            }
            self.missed.push_str(&other.missed);
            self
        }

        /// Redoes `merge` and scores the rules on each of its conflicts.
        fn merge(&mut self, root: &Path, repo: &gix::Repository, merge: &str, show: bool) {
            let run = |args: &[&str]| {
                let out = Command::new("git").args(args).current_dir(root).output();
                let out = out.unwrap();
                let printed = String::from_utf8_lossy(&out.stdout).into_owned();
                (out.status.code(), printed)
            };
            let read = |rev: &str, path: &str| {
                let object = repo.rev_parse_single(format!("{rev}:{path}").as_str());
                String::from_utf8(object.ok()?.object().ok()?.detach().data).ok()
            };
            let (ours, theirs) = (format!("{merge}^1"), format!("{merge}^2"));
            let tree = ["merge-tree", "--write-tree", "--name-only", "-z"];
            let (code, listed) = run(&[&tree[..], &[&ours, &theirs]].concat());
            if code != Some(1) {
                return;
            }
            self.conflicted += 1;
            let (_, base) = run(&["merge-base", &ours, &theirs]);
            let Some(base) = base.lines().next() else {
                return;
            };
            for path in listed.split('\0').skip(1).take_while(|p| !p.is_empty()) {
                let b = read(base, path).unwrap_or_default();
                let (Some(o), Some(t), Some(done)) =
                    (read(&ours, path), read(&theirs, path), read(merge, path))
                else {
                    continue;
                };
                let chunks = merge3(&b, &o, &t);
                let at: Vec<usize> = (0..chunks.len())
                    .filter(|i| matches!(chunks[*i], Chunk::Conflict { .. }))
                    .collect();
                self.conflicts += at.len();
                if Lang::from_path(path).is_some() {
                    self.readable += at.len();
                }
                let rules = ["same", "reformat", "apart", "entries"];
                let proposals = wand(path, [&b, &o, &t], &chunks, &rules);
                for (proposal, at) in proposals.into_iter().zip(at) {
                    let Some(proposal) = proposal else {
                        continue;
                    };
                    // 1 matched, 2 did not, 3 could not tell.
                    let region = committed_for(&done, &chunks, at);
                    let outcome = match region {
                        // Entries are looked for in the whole file, so there is always an answer.
                        None if proposal.rule != "entries" => 3,
                        _ if same(proposal.rule, region.unwrap_or(""), &done, &proposal.text) => 1,
                        _ => 2,
                    };
                    let name = path.rsplit('/').next().unwrap_or(path);
                    let file = format!("{} {name}", proposal.rule);
                    for row in [
                        self.by_rule.entry(proposal.rule).or_default(),
                        self.by_file.entry(file).or_default(),
                    ] {
                        row[0] += 1;
                        row[outcome] += 1;
                    }
                    if show && outcome == 2 {
                        let _ = writeln!(
                            self.missed,
                            "--- {} {path} ({})\nrule:\n{}committed:\n{}",
                            &merge[..8],
                            proposal.rule,
                            proposal.text,
                            region.unwrap_or("")
                        );
                    }
                }
            }
        }
    }

    /// Scores every rule on a repository's own merges: each merge commit is redone, each
    /// conflict is given to the rules, and a rule's result is compared (space aside) with what
    /// was committed. Run with
    /// `NIT_MERGE_CORPUS=<repository> cargo test -p nit-repo measure_the_wand -- --ignored --nocapture`;
    /// `NIT_MEASURE_SHOW=1` prints each result that did not match.
    #[test]
    #[ignore = "reads the repository NIT_MERGE_CORPUS names"]
    fn measure_the_wand_on_a_repositorys_merges() {
        let Ok(root) = std::env::var("NIT_MERGE_CORPUS") else {
            return;
        };
        let root = Path::new(&root);
        let show = std::env::var("NIT_MEASURE_SHOW").is_ok();
        let listed = Command::new("git")
            .args(["rev-list", "--all", "--min-parents=2", "--max-parents=2"])
            .current_dir(root)
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&listed.stdout).into_owned();
        let merges: Vec<&str> = listed.lines().collect();
        // One merge is independent of the next, so every core takes the next one not taken.
        // Each thread opens the repository once: a handle opened per read loads the pack
        // indexes again each time, which was most of this test's time on a large repository.
        let next = std::sync::atomic::AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map_or(4, usize::from);
        let tally = std::thread::scope(|scope| {
            let work = || {
                let repo = gix::open(root).unwrap();
                let mut tally = Tally::default();
                while let Some(merge) =
                    merges.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
                {
                    tally.merge(root, &repo, merge, show);
                }
                tally
            };
            let running: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
            let done = running.into_iter().map(|thread| thread.join().unwrap());
            done.fold(Tally::default(), Tally::add)
        });
        print!("{}", tally.missed);
        println!(
            "{} merges, {} with conflicts; {} conflicts, {} in files nit has a grammar for",
            merges.len(),
            tally.conflicted,
            tally.conflicts,
            tally.readable
        );
        println!("rule       applied  matched  did not  could not tell");
        for (rule, [applied, matched, not, unknown]) in tally.by_rule {
            println!("{rule:<10} {applied:>7}  {matched:>7}  {not:>7}  {unknown:>7}");
        }
        let mut files: Vec<_> = tally.by_file.into_iter().collect();
        files.sort_by_key(|(_, row)| std::cmp::Reverse(row[0]));
        for (file, [applied, matched, not, unknown]) in files.into_iter().take(25) {
            println!("file {file:<44} {applied:>6}  {matched:>6}  {not:>6}  {unknown:>6}");
        }
    }
}
