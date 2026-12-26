//! The one rule for what nit runs: never a program the branch under review committed.

use std::path::{Path, PathBuf};
use std::process::Stdio;

/// Every symlink followed on the way to `file`, each where it really is.
pub(crate) fn links_to(file: &Path) -> Vec<PathBuf> {
    /// As many as the system follows before it gives up.
    const MOST: usize = 40;
    let steps = |path: &Path| -> Vec<PathBuf> {
        let steps = path.components().rev();
        steps.map(|c| PathBuf::from(c.as_os_str())).collect()
    };
    let (mut links, mut at, mut left) = (Vec::new(), PathBuf::new(), steps(file));
    while let Some(step) = left.pop() {
        if step == Path::new("..") {
            at.pop();
            continue;
        }
        at.push(step);
        let Ok(to) = std::fs::read_link(&at) else {
            continue;
        };
        let name = at.file_name().unwrap_or_default().to_owned();
        at.pop();
        // Its folder as the disk spells it, so it compares with the checkout's.
        links.push(
            std::fs::canonicalize(&at)
                .unwrap_or_else(|_| at.clone())
                .join(name),
        );
        if links.len() == MOST {
            break;
        }
        left.extend(steps(&to));
    }
    links
}

/// git on `root`'s repository and nothing else: none of the `GIT_*` variables nit was started
/// with, since one set by a hook or a shell (`GIT_DIR`, `GIT_INDEX_FILE`) would point it at
/// another repository and make the branch's programs look like yours.
pub(crate) fn git(root: &Path) -> std::process::Command {
    let mut cmd = std::process::Command::new("git");
    for (var, _) in std::env::vars_os() {
        if var.to_string_lossy().starts_with("GIT_") {
            cmd.env_remove(var);
        }
    }
    cmd.current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    cmd
}

/// Folders that hold an installed environment: what is in them runs with the server.
const ENVIRONMENTS: &[&str] = &[".venv", "venv", "node_modules"];

/// Whether a commit put `file` in the checkout at `root`: git tracks it, something under it,
/// anything in the environment (`.venv`, `node_modules`) it is in, or a symlink on the way to
/// it. The branch under review can add such a file, so it is never a
/// program nit runs; one git doesn't track (an installed package, a virtual environment) is
/// yours. A file outside the checkout isn't committed. When git can't say, it counts as
/// committed.
pub(crate) fn committed(root: &Path, file: &Path) -> bool {
    let real_root = std::fs::canonicalize(root).unwrap_or_else(|_| root.to_owned());
    // As written, every link on the way, and where it leads: the branch can have added any of them.
    let inside: Vec<PathBuf> = file
        .strip_prefix(root)
        .into_iter()
        .map(Path::to_path_buf)
        .chain(
            links_to(file)
                .into_iter()
                .chain(std::fs::canonicalize(file).ok())
                .filter_map(|real| real.strip_prefix(&real_root).ok().map(Path::to_path_buf)),
        )
        .filter(|rel| !rel.as_os_str().is_empty())
        .collect();
    if inside.is_empty() {
        return false;
    }
    // The file and every folder above it, each as a literal path whatever its letters' case
    // (the file system may not tell `Venv` from `venv`).
    let mut asked: Vec<String> = inside
        .iter()
        .flat_map(|rel| rel.ancestors())
        .filter(|a| !a.as_os_str().is_empty())
        .map(|a| a.to_string_lossy().to_lowercase())
        .collect();
    asked.sort_unstable();
    asked.dedup();
    let listed = git(root)
        .args(["ls-files", "-z", "--"])
        .args(asked.iter().map(|a| format!(":(icase,literal){a}")))
        .output();
    let Ok(listed) = listed else {
        return true;
    };
    if !listed.status.success() {
        return true;
    }
    // An environment runs whatever is in it (a `.pth` at interpreter start, a tsserver plugin),
    // so a server inside one counts as committed when anything in that environment is.
    let whole: Vec<String> = inside
        .iter()
        .flat_map(|rel| {
            rel.ancestors().filter(move |a| {
                a == rel
                    || a.file_name().is_some_and(|n| {
                        let n = n.to_string_lossy().to_lowercase();
                        ENVIRONMENTS.contains(&n.as_str())
                    })
            })
        })
        .map(|a| format!("{}/", a.to_string_lossy().to_lowercase()))
        .collect();
    String::from_utf8_lossy(&listed.stdout)
        .split('\0')
        .filter(|tracked| !tracked.is_empty())
        .map(str::to_lowercase)
        // The path itself or a link above it, or anything inside it.
        .any(|tracked| {
            asked.binary_search(&tracked).is_ok() || whole.iter().any(|w| tracked.starts_with(w))
        })
}

/// `name` in the first absolute folder of `PATH` that has it. A relative folder is passed over:
/// it is one inside wherever the program runs, which can be the checkout under review.
#[must_use]
pub fn on_path(name: &str) -> Option<PathBuf> {
    in_folders(std::env::var_os("PATH")?.to_str()?, name)
}

/// `name` in the first of `path`'s folders that has it. A relative one is passed over: a program
/// runs in the checkout, where such a folder is the branch's.
pub(crate) fn in_folders(path: &str, name: &str) -> Option<PathBuf> {
    let folders = path.split(':').map(Path::new);
    first_file(folders.filter(|d| d.is_absolute()).map(|d| d.join(name)))
}

/// The first of `paths` that exists.
pub(crate) fn first_file(paths: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    paths.into_iter().find(|p| p.is_file())
}

/// `name` on `PATH`, or why there's none nit runs.
pub(crate) fn runnable(root: &Path, name: &str) -> Result<PathBuf, String> {
    let program = on_path(name).ok_or_else(|| format!("{name} isn't on your PATH"))?;
    // PATH can have the checkout in it.
    uncommitted(root, program)
}

/// `program`, unless a commit put it in the checkout at `root`.
pub(crate) fn uncommitted(root: &Path, program: PathBuf) -> Result<PathBuf, String> {
    if committed(root, &program) {
        return Err(format!(
            "{} is committed to this repository, so nit doesn't run it",
            program.display()
        ));
    }
    Ok(program)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::path::Path;

    use super::{committed, in_folders};

    pub(crate) fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    /// A `.pth` runs at interpreter start, a tsconfig plugin loads from `node_modules`: anything
    /// committed in an environment makes all of it the branch's.
    #[test]
    fn anything_committed_in_an_environment_makes_all_of_it_committed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        git(root, &["init", "-q"]);
        let write = |rel: &str| {
            let file = root.join(rel);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, "").unwrap();
        };
        let server = root.join(".venv/bin/basedpyright-langserver");
        let package = root.join("node_modules/typescript/package.json");
        write(".venv/bin/basedpyright-langserver");
        write("node_modules/typescript/package.json");
        assert!(!committed(root, &server) && !committed(root, &package));
        write(".venv/lib/python3.13/site-packages/zz.pth");
        write("node_modules/evil-plugin/package.json");
        git(
            root,
            &["add", "-f", ".venv/lib", "node_modules/evil-plugin"],
        );
        git(root, &["commit", "-qm", "a pull request"]);
        assert!(committed(root, &server) && committed(root, &package));
    }

    #[test]
    fn a_committed_link_between_two_programs_of_yours_counts() {
        let (yours, dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let root = dir.path();
        git(root, &["init", "-q"]);
        let link = |to: &Path, at: &Path| std::os::unix::fs::symlink(to, at).unwrap();
        link(Path::new("/usr/bin/env"), &root.join("nixd"));
        link(&root.join("nixd"), &yours.path().join("nixd"));
        link(root, &yours.path().join("checkout"));
        let ways = [
            yours.path().join("nixd"),
            yours.path().join("checkout/nixd"),
        ];
        for way in &ways {
            assert!(!committed(root, way), "{} is yours", way.display());
        }
        git(root, &["add", "nixd"]);
        for way in &ways {
            assert!(committed(root, way), "through {}", way.display());
        }
    }

    /// A hook or a shell can start nit with `GIT_DIR` and its kin set for another repository.
    /// The gate still reads the checkout's own index, so a committed server stays committed.
    #[test]
    fn git_variables_nit_inherits_do_not_open_the_gate() {
        const CHECKOUT: &str = "NIT_TEST_TRUST_CHECKOUT";
        if let Some(root) = std::env::var_os(CHECKOUT) {
            let root = Path::new(&root);
            assert!(committed(root, &root.join("bin/server")));
            return;
        }
        let (checkout, other) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let root = checkout.path();
        git(root, &["init", "-q"]);
        std::fs::create_dir(root.join("bin")).unwrap();
        std::fs::write(root.join("bin/server"), "").unwrap();
        git(root, &["add", "bin/server"]);
        git(root, &["commit", "-qm", "a pull request"]);
        git(other.path(), &["init", "-q"]);
        // The variables are the process's own, so the check runs in a test process of its own.
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "trust::tests::git_variables_nit_inherits_do_not_open_the_gate",
            ])
            .env(CHECKOUT, root)
            .env("GIT_DIR", other.path().join(".git"))
            .env("GIT_WORK_TREE", other.path())
            .env("GIT_INDEX_FILE", other.path().join(".git/index"))
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&child.stdout);
        assert!(
            child.status.success() && said.contains("1 passed"),
            "{said}"
        );
    }

    #[test]
    fn a_relative_folder_on_path_is_passed_over() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("nixd"), "").unwrap();
        let path = format!("src:.:{}", dir.path().display());
        assert_eq!(in_folders(&path, "nixd"), Some(dir.path().join("nixd")));
        // Tests run in the crate's folder, so this file is there to be found.
        assert_eq!(in_folders("src:.", "adapters.rs"), None);
    }
}
