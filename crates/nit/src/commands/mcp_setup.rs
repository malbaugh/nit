//! `nit mcp skill` and `nit mcp add <app>`: setting an agent up to use nit's tools, its skills
//! written where agents read them and nit added to an app's MCP servers.

use std::path::{Path, PathBuf};

use nit_ai::skills::{skill_files, SKILLS};
use nit_app::error::NitError;
use nit_app::term::{self, color as c};

/// Where nit's skills are written once, for every agent: `~/.agents/skills`, which Codex, Cursor,
/// Gemini CLI and opencode read.
fn shared_skills_dir() -> PathBuf {
    nit_app::store::home().join(".agents/skills")
}

/// Where Claude Code reads skills: `~/.claude/skills`, or under `CLAUDE_CONFIG_DIR` when that
/// is set. It doesn't read `~/.agents/skills`, so each skill is linked in from there.
fn claude_skills_dir() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR")
        .map_or_else(|| nit_app::store::home().join(".claude"), PathBuf::from)
        .join("skills")
}

/// `nit mcp skill`: installs the skills once in `~/.agents/skills` and links each into Claude
/// Code's skills (replacing older ones of nit's), or with `print` writes them to stdout.
///
/// # Errors
/// When a file can't be written.
pub fn skill(print: bool) -> anyhow::Result<()> {
    if print {
        let all: Vec<String> = SKILLS
            .iter()
            .flat_map(|(name, _)| skill_files(name).into_iter().map(move |f| (name, f)))
            .map(|(name, (path, text))| format!("<!-- {name}/{path} -->\n{text}"))
            .collect();
        print!("{}", all.join("\n"));
        return Ok(());
    }
    let shared = shared_skills_dir();
    write_skills(&shared)?;
    term::print(&format!(
        "  {} Installed nit's {} skills in {}, where Codex, Cursor, Gemini CLI and opencode read them",
        c::green("✓"),
        SKILLS.len(),
        term::tilde(&shared)
    ));
    let claude = claude_skills_dir();
    let placed = link_skills(&shared, &claude)?;
    let copied = placed.iter().any(|(_, p)| *p == Placed::Copied);
    term::print(&format!(
        "  {} {} them into {} for Claude Code",
        c::green("✓"),
        if copied { "Copied" } else { "Linked" },
        term::tilde(&claude)
    ));
    for (name, _) in placed.iter().filter(|(_, p)| *p == Placed::Kept) {
        term::warn(&format!(
            "{} is a folder of yours, not nit's, so Claude Code keeps it and won't see nit's {name}",
            term::tilde(&claude.join(name))
        ));
    }
    term::print(&c::dim(
        "  They teach an agent when to use nit's tools. For another agent: nit mcp skill --print",
    ));
    Ok(())
}

/// How a skill reached an agent's skills folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placed {
    Linked,
    /// Where a link can't be made.
    Copied,
    /// A folder of that name that isn't nit's stays.
    Kept,
}

/// Whether `dir` holds only files nit writes for the skill `name`, its SKILL.md among them.
fn nits_skill(dir: &Path, name: &str) -> bool {
    let files = skill_files(name);
    let nits =
        |file: &std::ffi::OsStr| file == "SKILL.md" || files.iter().any(|(path, _)| file == *path);
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .map(|e| e.map(|e| e.file_name()))
            .collect::<Result<Vec<_>, _>>()
            .is_ok_and(|names| names.iter().all(|n| nits(n)))
    }) && std::fs::read_to_string(dir.join("SKILL.md"))
        .is_ok_and(|s| s.starts_with(&format!("---\nname: {name}\n")))
}

/// Links each skill in `shared` into `dir` (`<dir>/<name>` → `<shared>/<name>`), so one copy
/// serves every agent and an update reaches them all. A link or a folder nit wrote is replaced;
/// anything else of that name is kept. Where a link can't be made, the skill is copied.
fn link_skills(shared: &Path, dir: &Path) -> std::io::Result<Vec<(&'static str, Placed)>> {
    std::fs::create_dir_all(dir)?;
    remove_old_skill(dir)?;
    SKILLS
        .iter()
        .map(|(name, _)| {
            let at = dir.join(name);
            match std::fs::symlink_metadata(&at) {
                Ok(m) if m.file_type().is_symlink() => std::fs::remove_file(&at)?,
                Ok(_) if nits_skill(&at, name) => std::fs::remove_dir_all(&at)?,
                Ok(_) => return Ok((*name, Placed::Kept)),
                Err(_) => {}
            }
            if std::os::unix::fs::symlink(shared.join(name), &at).is_ok() {
                return Ok((*name, Placed::Linked));
            }
            std::fs::create_dir_all(&at)?;
            for (path, _) in skill_files(name) {
                std::fs::copy(shared.join(name).join(path), at.join(path))?;
            }
            Ok((*name, Placed::Copied))
        })
        .collect()
}

/// Takes away the one skill nit shipped before these (`<dir>/nit`), when it is still nit's.
fn remove_old_skill(dir: &Path) -> std::io::Result<()> {
    let old = dir.join("nit");
    if nits_skill(&old, "nit") {
        std::fs::remove_dir_all(&old)?;
    }
    Ok(())
}

/// Writes each skill's files to `<dir>/<name>/` (its SKILL.md and the files beside it), and
/// takes away the one skill nit shipped before them (`<dir>/nit`) when nothing else is in its
/// folder. Returns the files written.
fn write_skills(dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    remove_old_skill(dir)?;
    SKILLS
        .iter()
        .flat_map(|(name, _)| skill_files(name).into_iter().map(move |f| (name, f)))
        .map(|(name, (path, text))| {
            let file = dir.join(name).join(path);
            std::fs::create_dir_all(dir.join(name))?;
            std::fs::write(&file, text)?;
            Ok(file)
        })
        .collect()
}

/// The path an app should start nit by: the one on your `PATH` when it is this nit (a
/// Homebrew or install.sh link, which an update keeps), else this binary's own.
fn nit_path() -> PathBuf {
    let me = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("nit"));
    let real = |p: &Path| std::fs::canonicalize(p).ok();
    std::env::var_os("PATH")
        .map_or_default(|paths| std::env::split_paths(&paths).collect::<Vec<_>>())
        .into_iter()
        .map(|dir| dir.join("nit"))
        .find(|p| p.is_file() && real(p).is_some() && real(p) == real(&me))
        .unwrap_or(me)
}

/// The app's config file, and the entry for nit in it, at the path `nit` is.
fn mcp_entry(
    app: &str,
    nit: &Path,
) -> Option<(PathBuf, &'static [&'static str], serde_json::Value)> {
    let home = nit_app::store::home();
    let nit = nit.display().to_string();
    match app {
        "claude-desktop" => {
            let dir = if cfg!(target_os = "macos") {
                home.join("Library/Application Support/Claude")
            } else {
                nit_app::env::config_home().join("Claude")
            };
            Some((
                dir.join("claude_desktop_config.json"),
                &["mcpServers", "nit"],
                serde_json::json!({"command": nit, "args": ["mcp"]}),
            ))
        }
        "opencode" => Some((
            nit_app::env::config_home().join("opencode/opencode.json"),
            &["mcp", "nit"],
            serde_json::json!({"type": "local", "command": [nit, "mcp"], "enabled": true}),
        )),
        _ => None,
    }
}

/// `text` (a JSON config, or empty for none yet) with `entry` set at `at`, every other key as it
/// was; `None` when the file isn't plain JSON (opencode allows comments), to add by hand.
fn with_entry(text: &str, at: &[&str], entry: serde_json::Value) -> Option<String> {
    let mut doc: serde_json::Value = if text.trim().is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(text).ok()?
    };
    let (last, path) = at.split_last()?;
    let mut node = &mut doc;
    for key in path {
        let map = node.as_object_mut()?;
        node = map
            .entry((*key).to_owned())
            .or_insert_with(|| serde_json::json!({}));
    }
    node.as_object_mut()?.insert((*last).to_owned(), entry);
    serde_json::to_string_pretty(&doc).ok().map(|t| t + "\n")
}

/// `nit mcp add <app>`: adds nit to the app's MCP servers in its own config file, keeping every
/// other setting (`print`: says what to add instead). The app starts nit outside any project, so
/// the tools follow the review open in nit, and the agent can name another.
///
/// # Errors
/// When the file can't be read or written, or isn't plain JSON (then it says what to add).
pub fn add(app: &str, print: bool) -> anyhow::Result<()> {
    let nit = nit_path();
    let Some((file, at, entry)) = mcp_entry(app, &nit) else {
        anyhow::bail!("nit doesn't know the app {app}");
    };
    let snippet = with_entry("", at, entry.clone()).unwrap_or_default();
    if print {
        print!("{snippet}");
        return Ok(());
    }
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e.into()),
    };
    let Some(updated) = with_entry(&text, at, entry) else {
        return Err(NitError::new(
            format!(
                "{} isn't plain JSON, so nit leaves it as it is",
                term::tilde(&file)
            ),
            Some(format!("Add this to it:\n{snippet}")),
            None,
        )
        .into());
    };
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&file, updated)?;
    let (name, then) = if app == "opencode" {
        (
            "opencode",
            "Its tools answer for the repository you run it in.",
        )
    } else {
        (
            "Claude Desktop",
            "Its tools follow the review open in nit; ask it to review a pull request and it opens that one.",
        )
    };
    term::print(&format!(
        "  {} Added nit to {name}'s MCP servers in {}",
        c::green("✓"),
        term::tilde(&file)
    ));
    term::print(&c::dim(&format!("  Restart {name}. {then}")));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_skills_are_claude_codes_format_and_install_where_it_reads_skills() {
        let ops: [&[&str]; 5] = [
            &[
                "`review`",
                "`impact`",
                "`checks`",
                "`diff`",
                "\"callers\"",
                "`search`",
            ],
            &[
                "`impact`",
                "exact",
                "by-name",
                "\"definition\"",
                "\"callers\"",
                "\"uses\"",
            ],
            &[
                "`checks`",
                "gh run view --log-failed --job",
                "`diff`",
                "`symbol`",
            ],
            &["`source`", "\"find\"", "\"at\"", "brew --prefix", "`read`"],
            &[
                "`review`",
                "\"target\"",
                "`diff`",
                "`impact`",
                "`checks`",
                "`pr`",
            ],
        ];
        for ((name, skill), ops) in SKILLS.iter().zip(ops) {
            let front = skill
                .strip_prefix(&format!("---\nname: {name}\ndescription: "))
                .unwrap_or_else(|| panic!("{name}"));
            assert!(front.split_once("\n---\n").is_some(), "{name}");
            for op in ops {
                assert!(skill.contains(op), "{name}: {op}");
            }
            // The one tool of earlier releases, and its operations, are gone from the skills.
            for old in [
                "\"op\"",
                "blast_radius",
                "semantic_diff",
                "read_file",
                "multi_grep",
            ] {
                assert!(!skill.contains(old), "{name}: {old}");
            }
        }

        let dir = tempfile::tempdir().unwrap();
        let skills = dir.path().join("skills");
        let old = skills.join("nit");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(
            old.join("SKILL.md"),
            "---\nname: nit\ndescription: old\n---\n",
        )
        .unwrap();
        let written = write_skills(&skills).unwrap();
        let files: Vec<(PathBuf, &str)> = SKILLS
            .iter()
            .flat_map(|(name, _)| {
                let dir = skills.join(name);
                skill_files(name)
                    .into_iter()
                    .map(move |(path, text)| (dir.join(path), text))
            })
            .collect();
        assert_eq!(
            written,
            files.iter().map(|(f, _)| f.clone()).collect::<Vec<_>>()
        );
        for (file, text) in &files {
            assert_eq!(&std::fs::read_to_string(file).unwrap(), text);
        }
        assert!(skills.join("nit-review-pr/structure.md").is_file());
        assert!(!old.exists(), "nit's older skill is taken away");

        // A folder named nit that holds something else is the person's, and stays.
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("SKILL.md"), "---\nname: nit\n---\n").unwrap();
        std::fs::write(old.join("notes.md"), "mine").unwrap();
        write_skills(&skills).unwrap();
        assert!(old.join("notes.md").exists());
    }

    #[test]
    fn each_skill_is_linked_into_claude_codes_folder_from_the_shared_one() {
        let home = tempfile::tempdir().unwrap();
        let (shared, claude) = (
            home.path().join(".agents/skills"),
            home.path().join(".claude/skills"),
        );
        write_skills(&shared).unwrap();
        let [(review, review_skill), (breaks, _), ..] = SKILLS;
        // An install from before links: nit's own folder, with a file beside its SKILL.md,
        // replaced by a link.
        std::fs::create_dir_all(claude.join(review)).unwrap();
        std::fs::write(claude.join(review).join("SKILL.md"), review_skill).unwrap();
        std::fs::write(claude.join(review).join("structure.md"), "older").unwrap();
        // A folder of the person's that happens to share a name: kept.
        std::fs::create_dir_all(claude.join(breaks)).unwrap();
        std::fs::write(claude.join(breaks).join("SKILL.md"), "mine").unwrap();

        let placed = link_skills(&shared, &claude).unwrap();
        assert_eq!(placed.len(), SKILLS.len());
        assert_eq!(placed[0], (review, Placed::Linked));
        assert_eq!(placed[1], (breaks, Placed::Kept));
        assert_eq!(
            std::fs::read_to_string(claude.join(breaks).join("SKILL.md")).unwrap(),
            "mine"
        );
        for (name, skill) in SKILLS.iter().filter(|(n, _)| *n != breaks) {
            let at = claude.join(name);
            assert!(
                std::fs::symlink_metadata(&at)
                    .unwrap()
                    .file_type()
                    .is_symlink(),
                "{name}"
            );
            assert_eq!(std::fs::read_link(&at).unwrap(), shared.join(name));
            assert_eq!(
                &std::fs::read_to_string(at.join("SKILL.md")).unwrap(),
                skill
            );
        }
        assert!(
            std::fs::read_to_string(claude.join(review).join("structure.md"))
                .unwrap()
                .starts_with("# Structure")
        );
        // Again, as an update does: the links are made anew, nothing else changes.
        assert_eq!(link_skills(&shared, &claude).unwrap(), placed);
    }

    #[test]
    fn nit_goes_in_beside_the_apps_other_servers_and_settings() {
        let nit = Path::new("/opt/homebrew/bin/nit");
        let (_, at, entry) = mcp_entry("claude-desktop", nit).unwrap();
        let before = r#"{"mcpServers": {"other": {"command": "x"}}, "theme": "dark"}"#;
        let after: serde_json::Value =
            serde_json::from_str(&with_entry(before, at, entry).unwrap()).unwrap();
        assert_eq!(after["theme"], "dark");
        assert_eq!(after["mcpServers"]["other"]["command"], "x");
        assert_eq!(
            after["mcpServers"]["nit"]["command"],
            "/opt/homebrew/bin/nit"
        );
        assert_eq!(after["mcpServers"]["nit"]["args"][0], "mcp");

        let (_, at, entry) = mcp_entry("opencode", nit).unwrap();
        let fresh: serde_json::Value =
            serde_json::from_str(&with_entry("", at, entry.clone()).unwrap()).unwrap();
        assert_eq!(fresh["mcp"]["nit"]["command"][1], "mcp");
        assert_eq!(fresh["mcp"]["nit"]["type"], "local");
        // opencode allows comments; nit doesn't rewrite what it can't read whole.
        assert_eq!(with_entry("{ // mine\n}", at, entry), None);
        assert!(mcp_entry("notepad", nit).is_none());
    }
}
