//! Who last changed each line of one file, on both sides of the review: the checkout's lines as
//! they are now, and the base's lines the review removes. The People pane counts them by person
//! and marks a person's lines in the diff; the diff labels each line with its author and age.
//!
//! The same people as the rest of People: one person is one name or email however many they
//! commit from ([`Seen`]), known as you or an author of the change ([`Known`]).

use std::path::Path;

use ahash::AHashMap as HashMap;
use serde::Serialize;

use super::{git_said, kept_ranges, line_count, Identity, Known, Person, Role, Seen};
use crate::git;

/// Who last changed each line of a file, read for the review that changes it.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct LineAuthors {
    /// Everyone who last changed a line here, on either side.
    pub people: Vec<LineAuthor>,
    pub commits: Vec<LineCommit>,
    /// The checkout's lines, as runs of lines one commit last changed.
    pub new: Vec<LineRun>,
    /// The base's lines that the review removes, likewise.
    pub old: Vec<LineRun>,
    /// More lines were removed than were read.
    pub cut: bool,
    /// git took too long on a side: what it did say is all there is.
    pub slow: bool,
}

/// Someone who last changed a line of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct LineAuthor {
    #[serde(flatten)]
    pub who: Identity,
    /// The email of the first of their commits read.
    pub email: String,
    /// They are you, or an author of the change.
    pub role: Option<Role>,
}

/// A commit that last changed lines of the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct LineCommit {
    pub sha: String,
    pub subject: String,
    /// When its author made it, in milliseconds.
    pub at: i64,
    /// Its author, in `people`.
    pub person: usize,
}

/// Lines in a row that one commit last changed: `lines` of them from `line`. No commit: they
/// aren't committed yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[cfg_attr(any(test, feature = "testing"), derive(ts_rs::TS))]
pub struct LineRun {
    pub line: u32,
    pub lines: u32,
    pub commit: Option<usize>,
}

/// Who last changed each line of `path` as the checkout has it, and of the lines `removed`
/// (ranges of line numbers there) of `at_base`, its name at the base commit `base`: `None` for
/// a file the review adds.
pub async fn line_authors(
    root: &Path,
    base: &str,
    path: &str,
    at_base: Option<&str>,
    removed: &[(u32, u32)],
    known: &Known,
) -> LineAuthors {
    let new = async {
        let said = git_said(root, &["blame", "--porcelain", "--", path], None).await;
        match said.text.as_deref() {
            Some(text) => (porcelain(text), said.slow),
            // A file git doesn't have yet is all new: none of it is committed.
            None if !said.slow => (uncommitted(root, path).await, false),
            None => (Blamed::default(), true),
        }
    };
    let old = async {
        let Some(old) = at_base else {
            return (Blamed::default(), false, false);
        };
        let Some(bytes) = git::bytes_at_ref(root, base, old).await else {
            return (Blamed::default(), false, false);
        };
        let (ranges, cut) = kept_ranges(removed, line_count(&bytes));
        if ranges.is_empty() {
            return (Blamed::default(), cut, false);
        }
        let spans: Vec<String> = ranges.iter().map(|(a, b)| format!("-L{a},{b}")).collect();
        let mut args = vec!["blame", "--porcelain"];
        args.extend(spans.iter().map(String::as_str));
        args.extend([base, "--", old]);
        let said = git_said(root, &args, None).await;
        let blamed = said.text.as_deref().map_or_default(porcelain);
        (blamed, cut, said.slow)
    };
    let ((new, new_slow), (old, cut, old_slow)) = tokio::join!(new, old);
    let mut authors = LineAuthors {
        cut,
        slow: new_slow || old_slow,
        ..LineAuthors::default()
    };
    let mut seen: Seen<usize> = Seen::default();
    let mut commits: HashMap<String, usize> = HashMap::new();
    for side in [&new, &old] {
        for (sha, info) in &side.commits {
            if commits.contains_key(sha) {
                continue;
            }
            let person = Person {
                name: info.author.clone(),
                email: info.email.clone(),
            };
            let at = if let Some(at) = seen.find(&person) {
                authors.people[at].who.add(&person);
                at
            } else {
                let mut who = Identity::named(&person.name);
                who.add(&person);
                authors.people.push(LineAuthor {
                    who,
                    email: person.email.clone(),
                    role: None,
                });
                authors.people.len() - 1
            };
            seen.add(at, &authors.people[at].who);
            commits.insert(sha.clone(), authors.commits.len());
            authors.commits.push(LineCommit {
                sha: sha.clone(),
                subject: info.subject.clone(),
                at: info.at,
                person: at,
            });
        }
    }
    for person in &mut authors.people {
        person.role = known.role(person.who.keys());
    }
    authors.new = runs(&new.lines, &commits);
    authors.old = runs(&old.lines, &commits);
    authors
}

/// What one `git blame --porcelain` said: each line's number and commit, and each commit.
#[derive(Debug, Default)]
struct Blamed {
    /// Each line blamed, and its commit; none for a line that isn't committed.
    lines: Vec<(u32, Option<String>)>,
    /// By sha, in the order they came up.
    commits: Vec<(String, Commit)>,
}

#[derive(Debug, Default, Clone)]
struct Commit {
    author: String,
    email: String,
    subject: String,
    at: i64,
}

/// `git blame --porcelain`: each line is "<sha> <old line> <line>[ <count>]", then, the first time
/// a commit comes up, a line for each thing known of it, then a tab and the line's own text. The
/// commit of all zeros is the lines not committed yet.
fn porcelain(said: &str) -> Blamed {
    let mut blamed = Blamed::default();
    let mut places: HashMap<&str, usize> = HashMap::new();
    let mut at: Option<(u32, &str)> = None;
    for line in said.lines() {
        if line.starts_with('\t') {
            if let Some((number, sha)) = at.take() {
                let committed = !sha.bytes().all(|b| b == b'0');
                blamed
                    .lines
                    .push((number, committed.then(|| sha.to_owned())));
            }
            continue;
        }
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
        if key.len() >= 40 && key.bytes().all(|b| b.is_ascii_hexdigit()) {
            let number = rest.split(' ').nth(1).and_then(|n| n.parse().ok());
            at = number.map(|n| (n, key));
            if !key.bytes().all(|b| b == b'0') {
                places.entry(key).or_insert_with(|| {
                    blamed.commits.push((key.to_owned(), Commit::default()));
                    blamed.commits.len() - 1
                });
            }
            continue;
        }
        let Some(commit) = at
            .and_then(|(_, sha)| places.get(sha))
            .and_then(|&i| blamed.commits.get_mut(i))
            .map(|(_, c)| c)
        else {
            continue;
        };
        match key {
            "author" => rest.clone_into(&mut commit.author),
            "author-mail" => {
                let email = rest.trim_start_matches('<').trim_end_matches('>');
                email.clone_into(&mut commit.email);
            }
            "author-time" => commit.at = rest.parse::<i64>().unwrap_or(0) * 1000,
            "summary" => rest.clone_into(&mut commit.subject),
            _ => {}
        }
    }
    blamed
}

/// A file git can't blame because it doesn't have it yet: every line of it, uncommitted.
async fn uncommitted(root: &Path, path: &str) -> Blamed {
    let Ok(bytes) = tokio::fs::read(root.join(path)).await else {
        return Blamed::default();
    };
    Blamed {
        lines: (1..=line_count(&bytes)).map(|n| (n, None)).collect(),
        commits: Vec::new(),
    }
}

/// The lines, in order, as runs of lines in a row that one commit last changed.
fn runs(lines: &[(u32, Option<String>)], commits: &HashMap<String, usize>) -> Vec<LineRun> {
    let mut sorted: Vec<(u32, Option<usize>)> = lines
        .iter()
        .map(|(n, sha)| (*n, sha.as_ref().and_then(|s| commits.get(s).copied())))
        .collect();
    sorted.sort_unstable_by_key(|(n, _)| *n);
    let mut runs: Vec<LineRun> = Vec::new();
    for (line, commit) in sorted {
        match runs.last_mut() {
            Some(run) if run.commit == commit && run.line + run.lines == line => run.lines += 1,
            _ => runs.push(LineRun {
                line,
                lines: 1,
                commit,
            }),
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::{git, repo};

    fn commit_as(d: &Path, (name, email): (&str, &str), path: &str, text: &str) {
        std::fs::write(d.join(path), text).unwrap();
        git(d, &["add", "."]);
        let author = format!("{name} <{email}>");
        git(
            d,
            &[
                "commit",
                "-q",
                "--author",
                &author,
                "-m",
                &format!("{name}'s {path}"),
            ],
        );
    }

    const ADA: (&str, &str) = ("Ada", "ada@acme.io");
    const BOB: (&str, &str) = ("Bob", "1234+bob@users.noreply.github.com");

    /// The checkout's lines by who last changed them, the base's removed lines by theirs, and the
    /// lines not committed yet as such; one person whatever email they used, known as the author.
    #[tokio::test]
    async fn each_line_on_both_sides_names_who_last_changed_it() {
        let dir = repo();
        let d = dir.path();
        commit_as(d, ADA, "p.ts", "a1\na2\na3\na4\n");
        commit_as(d, BOB, "p.ts", "a1\nb2\nb3\na4\n");
        let base = git(d, &["rev-parse", "HEAD"]).trim().to_owned();
        // The review: Ada, from another address, changes line 4; line 1 is changed and not committed.
        commit_as(d, ("Ada", "ada@home.io"), "p.ts", "a1\nb2\nb3\nada again\n");
        std::fs::write(d.join("p.ts"), "mine\nb2\nb3\nada again\n").unwrap();
        let mut known = Known::default();
        known.authors.insert("ada@home.io".into());
        let read = line_authors(d, &base, "p.ts", Some("p.ts"), &[(1, 1), (4, 4)], &known).await;

        assert!(!read.slow && !read.cut);
        let mut names: Vec<(&str, Option<Role>, Option<&str>)> = read
            .people
            .iter()
            .map(|p| (p.who.name.as_str(), p.role, p.who.handle.as_deref()))
            .collect();
        names.sort_unstable_by_key(|(name, _, _)| *name);
        assert_eq!(
            names,
            [
                ("Ada", Some(Role::Author), None),
                ("Bob", None, Some("@bob"))
            ]
        );
        let by = |run: &LineRun| {
            let who = run
                .commit
                .map(|c| read.people[read.commits[c].person].who.name.as_str());
            (run.line, run.lines, who)
        };
        let new: Vec<_> = read.new.iter().map(by).collect();
        assert_eq!(
            new,
            [(1, 1, None), (2, 2, Some("Bob")), (4, 1, Some("Ada"))]
        );
        let old: Vec<_> = read.old.iter().map(by).collect();
        assert_eq!(old, [(1, 1, Some("Ada")), (4, 1, Some("Ada"))]);
        let newest = read.commits[read.new[2].commit.unwrap()].clone();
        assert_eq!(newest.subject, "Ada's p.ts");
        assert!(newest.at > 0);
    }

    /// A file git doesn't have is all uncommitted; one the review adds has no base side.
    #[tokio::test]
    async fn a_new_file_is_all_uncommitted() {
        let dir = repo();
        let d = dir.path();
        std::fs::write(d.join("new.ts"), "x\ny\n").unwrap();
        let read = line_authors(d, "HEAD", "new.ts", None, &[], &Known::default()).await;
        assert_eq!(
            read.new,
            [LineRun {
                line: 1,
                lines: 2,
                commit: None
            }]
        );
        assert_eq!(read.old, []);
        assert_eq!(read.people, []);
    }
}
