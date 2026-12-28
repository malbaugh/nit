//! Snapshots of the working tree before and after an agent's edits, for its diff and undo.
//!
//! A shadow git repo: its own git directory and index, the checkout as its
//! work tree, and the real repo's objects through `objects/info/alternates`. Your branch, index
//! and stash are never touched. A snapshot is a tree id; the agent's changes are the diff between
//! the trees before and after it ran.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};
use tokio::process::Command;
use tokio::sync::{Mutex, OnceCell};

use nit_app::types::ChangedFile;

pub struct Snapshots {
    root: PathBuf,
    dir: PathBuf,
    ready: OnceCell<()>,
    /// Held while the shadow index is written: git refuses a second writer.
    index: Mutex<()>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Undone {
    pub restored: Vec<String>,
    pub kept: Vec<String>,
}

/// git's output, or an error with what it printed to stderr.
async fn output(cmd: Command) -> anyhow::Result<String> {
    match crate::git::finished(cmd).await {
        Ok(out) => Ok(out),
        Err(crate::git::Failed::NotStarted) => anyhow::bail!("couldn't run git"),
        Err(crate::git::Failed::Said(said)) => anyhow::bail!("git: {said}"),
    }
}

impl Snapshots {
    #[must_use]
    pub fn new(root: &Path, project: &str) -> Self {
        // sha1 of the root as the Bun server named it, so its snapshots can still be undone.
        let hash = format!("{:x}", Sha1::digest(root.to_string_lossy().as_bytes()));
        let dir = nit_app::store::data_dir()
            .join("snapshot")
            .join(project)
            .join(&hash[..16]);
        Self::in_dir(root, dir)
    }

    fn in_dir(root: &Path, dir: PathBuf) -> Self {
        Self {
            root: root.to_owned(),
            dir,
            ready: OnceCell::new(),
            index: Mutex::new(()),
        }
    }

    /// git on the shadow repo.
    fn git(&self, args: &[&str]) -> Command {
        let mut cmd = crate::git::isolated(&self.root);
        cmd.args(args)
            .env("GIT_DIR", &self.dir)
            .env("GIT_WORK_TREE", &self.root)
            .env("GIT_INDEX_FILE", self.dir.join("index"))
            // The files undo puts back are named, never matched as patterns.
            .env(crate::git::LITERAL_PATHS.0, crate::git::LITERAL_PATHS.1);
        cmd
    }

    /// A path the real repo names, made absolute.
    async fn real(&self, args: &[&str]) -> anyhow::Result<PathBuf> {
        let mut cmd = crate::git::command(&self.root);
        cmd.args(args);
        let p = output(cmd).await?;
        Ok(self.root.join(p.trim()))
    }

    async fn ensure(&self) -> anyhow::Result<()> {
        // A failure isn't kept: the next call tries again.
        self.ready.get_or_try_init(|| self.init()).await?;
        Ok(())
    }

    async fn init(&self) -> anyhow::Result<()> {
        let dir = &self.dir;
        if !dir.join("HEAD").exists() {
            std::fs::create_dir_all(dir)?;
            let mut cmd = crate::git::command(&self.root);
            cmd.args(["init", "-q", "--bare"]).arg(dir);
            output(cmd).await?;
        }
        // Reuse the repo's objects, and its local ignore rules (.gitignore files apply anyway).
        let common = self.real(&["rev-parse", "--git-common-dir"]).await?;
        std::fs::create_dir_all(dir.join("objects/info"))?;
        std::fs::write(
            dir.join("objects/info/alternates"),
            format!("{}\n", common.join("objects").display()),
        )?;
        std::fs::create_dir_all(dir.join("info"))?;
        if common.join("info/exclude").exists() {
            nit_app::clone::copy(&common.join("info/exclude"), &dir.join("info/exclude"))?;
        }
        // Start from the real index: it carries file stats, so the first snapshot only hashes
        // what changed instead of the whole checkout.
        if !dir.join("index").exists() {
            let index = self.real(&["rev-parse", "--git-path", "index"]).await?;
            if index.exists() {
                nit_app::clone::copy(&index, &dir.join("index"))?;
            }
        }
        Ok(())
    }

    /// Records the checkout as it is now and returns the tree id.
    ///
    /// # Errors
    /// When git fails.
    pub async fn take(&self) -> anyhow::Result<String> {
        self.ensure().await?;
        let _one = self.index.lock().await;
        output(self.git(&["add", "-A", "."])).await?;
        Ok(output(self.git(&["write-tree"])).await?.trim().to_owned())
    }

    /// Unified diff between two snapshots, for the "agent's changes" view.
    ///
    /// # Errors
    /// When git fails.
    pub async fn diff(&self, from: &str, to: &str) -> anyhow::Result<String> {
        self.ensure().await?;
        let mut args = crate::git::PATCH.to_vec();
        args.extend([from, to]);
        output(self.git(&args)).await
    }

    /// Files that differ between two snapshots, with git's status letter (A, M, D…).
    ///
    /// # Errors
    /// When git fails.
    pub async fn changed(&self, from: &str, to: &str) -> anyhow::Result<Vec<ChangedFile>> {
        self.ensure().await?;
        let text =
            output(self.git(&["diff", "--name-status", "--no-renames", "-z", from, to])).await?;
        let parts: Vec<&str> = text.split('\0').filter(|s| !s.is_empty()).collect();
        Ok(parts
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| ChangedFile {
                status: p[0].to_owned(),
                path: p[1].to_owned(),
            })
            .collect())
    }

    /// Puts back the files the agent changed (between `before` and `after`). A file you edited
    /// after the agent ran is left alone and reported, so undo never loses your work.
    ///
    /// # Errors
    /// When git fails.
    pub async fn undo(&self, before: &str, after: &str) -> anyhow::Result<Undone> {
        let agent = self.changed(before, after).await?;
        let now = self.take().await?;
        let touched: HashSet<String> = self
            .changed(after, &now)
            .await?
            .into_iter()
            .map(|c| c.path)
            .collect();
        let mut done = Undone {
            restored: Vec::new(),
            kept: Vec::new(),
        };
        let mut back = Vec::new();
        for ChangedFile { status, path } in agent {
            if touched.contains(&path) {
                done.kept.push(path);
                continue;
            }
            if status == "A" {
                match std::fs::remove_file(self.root.join(&path)) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                    _ => {}
                }
            } else {
                back.push(path.clone());
            }
            done.restored.push(path);
        }
        if !back.is_empty() {
            let mut args = vec!["checkout", before, "--"];
            args.extend(back.iter().map(String::as_str));
            let _one = self.index.lock().await;
            output(self.git(&args)).await?;
        }
        self.take().await?; // keep the shadow index in step with the files
        Ok(done)
    }
}

/// Removes shadow snapshot repositories whose index or folder hasn't been written for
/// `older_than`, and returns how many were removed. Called by the daemon's daily upkeep.
#[must_use]
pub fn prune(older_than: std::time::Duration) -> usize {
    prune_in(&nit_app::store::data_dir().join("snapshot"), older_than)
}

fn prune_in(root: &Path, older_than: std::time::Duration) -> usize {
    let now = std::time::SystemTime::now();
    let Ok(projects) = std::fs::read_dir(root) else {
        return 0;
    };
    let mut removed = 0;
    for project in projects.flatten() {
        if !project.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let Ok(dirs) = std::fs::read_dir(project.path()) else {
            continue;
        };
        for dir in dirs.flatten() {
            if !dir.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let at = dir.path();
            let touched = std::fs::metadata(at.join("index"))
                .and_then(|m| m.modified())
                .or_else(|_| std::fs::metadata(&at).and_then(|m| m.modified()));
            let old = touched
                .ok()
                .and_then(|t| now.duration_since(t).ok())
                .is_some_and(|age| age > older_than);
            if old && std::fs::remove_dir_all(&at).is_ok() {
                removed += 1;
            }
        }
        let _ = std::fs::remove_dir(project.path());
    }
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::git;

    #[test]
    fn old_snapshot_repos_are_pruned_and_recent_ones_kept() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("snapshot");
        let make = |project: &str, hash: &str| {
            let at = root.join(project).join(hash);
            std::fs::create_dir_all(&at).unwrap();
            std::fs::write(at.join("index"), "x").unwrap();
            at
        };
        let old = make("p", "old");
        let young = make("p", "young");
        let file = std::fs::File::options()
            .write(true)
            .open(old.join("index"))
            .unwrap();
        file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_hours(24 * 60))
            .unwrap();
        assert_eq!(prune_in(&root, std::time::Duration::from_hours(24 * 30)), 1);
        assert!(!old.exists());
        assert!(young.exists());
    }

    fn change(status: &str, path: &str) -> ChangedFile {
        ChangedFile {
            status: status.into(),
            path: path.into(),
        }
    }

    /// A committed repo, and snapshots kept beside it rather than in nit's data folder.
    fn setup() -> (tempfile::TempDir, PathBuf, Snapshots) {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir(&repo).unwrap();
        git(&repo, &["init", "-q", "-b", "main"]);
        std::fs::write(repo.join("a.ts"), "export const a = 1;\n").unwrap();
        std::fs::write(repo.join("b.ts"), "export const b = 2;\n").unwrap();
        std::fs::write(repo.join("gone.ts"), "export const gone = 3;\n").unwrap();
        std::fs::write(repo.join(".gitignore"), "secret.env\n").unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", "init"]);
        let snaps = Snapshots::in_dir(&repo, dir.path().join("data/snapshot"));
        (dir, repo, snaps)
    }

    #[tokio::test]
    async fn the_agents_changes_are_the_diff_between_snapshots_undo_puts_them_back() {
        let (_dir, repo, snaps) = setup();
        let write = |p: &str, s: &str| std::fs::write(repo.join(p), s).unwrap();
        let read = |p: &str| std::fs::read_to_string(repo.join(p)).unwrap();
        write("b.ts", "export const b = 22;\n"); // yours, before the agent: not its change
        let before = snaps.take().await.unwrap();
        let real_index = git(&repo, &["ls-files", "-s"]);

        // The agent edits one file, adds one, deletes one.
        write("a.ts", "export const a = 10;\n");
        write("new.ts", "export const fresh = true;\n");
        std::fs::remove_file(repo.join("gone.ts")).unwrap();
        write("secret.env", "TOKEN=x\n"); // ignored: never part of a snapshot
        let after = snaps.take().await.unwrap();

        assert_eq!(
            snaps.changed(&before, &after).await.unwrap(),
            [
                change("M", "a.ts"),
                change("D", "gone.ts"),
                change("A", "new.ts")
            ]
        );
        assert!(snaps
            .diff(&before, &after)
            .await
            .unwrap()
            .contains("+export const a = 10;"));
        assert_eq!(git(&repo, &["ls-files", "-s"]), real_index); // the real index never moves

        let r = snaps.undo(&before, &after).await.unwrap();
        assert_eq!(
            r,
            Undone {
                restored: vec!["a.ts".into(), "gone.ts".into(), "new.ts".into()],
                kept: vec![]
            }
        );
        assert_eq!(read("a.ts"), "export const a = 1;\n");
        assert_eq!(read("gone.ts"), "export const gone = 3;\n");
        assert!(!repo.join("new.ts").exists());
        assert_eq!(read("b.ts"), "export const b = 22;\n"); // your earlier edit stays
        assert_eq!(read("secret.env"), "TOKEN=x\n");
    }

    /// The watcher reads what the agent changed while an answer is being kept.
    #[tokio::test]
    async fn snapshots_asked_for_at_once_wait_for_each_other() {
        let (_dir, repo, snaps) = setup();
        for n in 0..5 {
            std::fs::write(repo.join("a.ts"), format!("export const a = {n};\n")).unwrap();
            let (one, two, three) = tokio::join!(snaps.take(), snaps.take(), snaps.take());
            assert_eq!(one.unwrap(), two.unwrap());
            three.unwrap();
        }
    }

    /// Undo names the files it puts back: `[id]` in a path is not a pattern for `i` beside it.
    #[tokio::test]
    async fn undo_puts_back_a_path_with_brackets_and_not_the_file_beside_it() {
        let (_dir, repo, snaps) = setup();
        let write = |p: &str, s: &str| {
            std::fs::create_dir_all(repo.join(p).parent().unwrap()).unwrap();
            std::fs::write(repo.join(p), s).unwrap();
        };
        let read = |p: &str| std::fs::read_to_string(repo.join(p)).unwrap();
        write("app/[id]/page.ts", "route\n");
        write("app/i/page.ts", "beside\n");
        let before = snaps.take().await.unwrap();
        write("app/[id]/page.ts", "route, by the agent\n");
        write("app/i/page.ts", "beside, by the agent\n");
        let after = snaps.take().await.unwrap();
        write("app/i/page.ts", "beside, by you since\n");

        let r = snaps.undo(&before, &after).await.unwrap();
        assert_eq!(r.restored, ["app/[id]/page.ts"]);
        assert_eq!(r.kept, ["app/i/page.ts"]);
        assert_eq!(read("app/[id]/page.ts"), "route\n");
        assert_eq!(read("app/i/page.ts"), "beside, by you since\n");
    }

    #[tokio::test]
    async fn undo_leaves_a_file_you_edited_after_the_agent_ran() {
        let (_dir, repo, snaps) = setup();
        let write = |p: &str, s: &str| std::fs::write(repo.join(p), s).unwrap();
        let before = snaps.take().await.unwrap();
        write("a.ts", "export const a = 100;\n"); // the agent
        write("b.ts", "export const b = 200;\n"); // the agent
        let after = snaps.take().await.unwrap();
        write("a.ts", "export const a = 100; // reviewed\n"); // you, afterwards

        let r = snaps.undo(&before, &after).await.unwrap();
        assert_eq!(
            r,
            Undone {
                restored: vec!["b.ts".into()],
                kept: vec!["a.ts".into()]
            }
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("a.ts")).unwrap(),
            "export const a = 100; // reviewed\n"
        );
        assert_eq!(
            std::fs::read_to_string(repo.join("b.ts")).unwrap(),
            "export const b = 2;\n"
        );
    }

    /// nit started from a git hook inherits variables that name the hook's repository.
    #[test]
    fn a_snapshot_is_of_its_own_folder_whatever_repository_the_environment_names() {
        const CHILD: &str = "NIT_TEST_SNAPSHOT_OF";
        if let Some(repo) = std::env::var_os(CHILD) {
            let repo = PathBuf::from(repo);
            let snaps = Snapshots::in_dir(&repo, repo.with_file_name("snapshot"));
            let runtime = tokio::runtime::Runtime::new().unwrap();
            runtime.block_on(snaps.take()).unwrap();
            return;
        }
        let (dir, repo, _) = setup();
        let other = dir.path().join("other");
        std::fs::create_dir(&other).unwrap();
        git(&other, &["init", "-q"]);
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "snapshot::tests::a_snapshot_is_of_its_own_folder_whatever_repository_the_environment_names"])
            .env(CHILD, &repo)
            .env("GIT_DIR", other.join(".git"))
            .env("GIT_INDEX_FILE", other.join(".git/index"))
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stdout)
        );
        let shared = std::fs::read_to_string(dir.path().join("snapshot/objects/info/alternates"));
        assert_eq!(
            Path::new(shared.unwrap().trim()).canonicalize().unwrap(),
            repo.join(".git/objects").canonicalize().unwrap()
        );
    }
}
