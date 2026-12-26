//! What a lockfile's change does to the packages it pins: which were added, removed and moved to
//! another version, read from both sides of the file. A lockfile's diff runs to thousands of lines
//! a person can't review; the packages are what they can.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

/// The lockfiles read, by file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Cargo,
    Go,
}

fn format_of(path: &str) -> Option<Format> {
    Some(match path.rsplit('/').next()? {
        "package-lock.json" | "npm-shrinkwrap.json" => Format::Npm,
        "pnpm-lock.yaml" => Format::Pnpm,
        "yarn.lock" => Format::Yarn,
        "bun.lock" => Format::Bun,
        "Cargo.lock" => Format::Cargo,
        "go.sum" => Format::Go,
        _ => return None,
    })
}

/// Whether nit reads the packages of the file at `path`.
#[must_use]
pub fn is_lockfile(path: &str) -> bool {
    format_of(path).is_some()
}

/// A package on one side only, at the versions it is pinned to.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Package {
    pub name: String,
    pub versions: Vec<String>,
}

/// A package on both sides at other versions: the ones it no longer has, and the ones it now has.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Update {
    pub name: String,
    pub from: Vec<String>,
    pub to: Vec<String>,
}

/// What a lockfile's change does to its packages.
#[derive(Debug, Serialize, PartialEq, Eq)]
pub struct Changes {
    pub added: Vec<Package>,
    pub removed: Vec<Package>,
    pub updated: Vec<Update>,
    /// Packages on both sides at the same versions.
    pub same: usize,
}

/// Each package's name and the versions it is pinned to.
type Pins = BTreeMap<String, BTreeSet<String>>;

/// The change to the packages of the lockfile at `path`, from its `old` text to its `new` one
/// (`None`: the side doesn't have the file). `None` when nit doesn't read this kind of file, or a
/// side isn't one it can read: the lines are shown instead.
#[must_use]
pub fn changes(path: &str, old: Option<&[u8]>, new: Option<&[u8]>) -> Option<Changes> {
    let format = format_of(path)?;
    let pins = |bytes: Option<&[u8]>| match bytes {
        None => Some(Pins::new()),
        Some(bytes) => pins_of(format, std::str::from_utf8(bytes).ok()?),
    };
    Some(compare(pins(old)?, pins(new)?))
}

fn compare(old: Pins, mut new: Pins) -> Changes {
    let mut changes = Changes {
        added: Vec::new(),
        removed: Vec::new(),
        updated: Vec::new(),
        same: 0,
    };
    for (name, was) in old {
        let Some(now) = new.remove(&name) else {
            changes.removed.push(Package {
                name,
                versions: sorted(was),
            });
            continue;
        };
        if was == now {
            changes.same += 1;
            continue;
        }
        changes.updated.push(Update {
            name,
            from: sorted(was.difference(&now).cloned().collect()),
            to: sorted(now.difference(&was).cloned().collect()),
        });
    }
    changes.added = new
        .into_iter()
        .map(|(name, versions)| Package {
            name,
            versions: sorted(versions),
        })
        .collect();
    changes
}

/// Versions oldest first: numbers compared as numbers, so 4.17.9 comes before 4.17.10.
fn sorted(versions: BTreeSet<String>) -> Vec<String> {
    let mut versions: Vec<String> = versions.into_iter().collect();
    versions.sort_by(|a, b| by_number(a, b));
    versions
}

fn by_number(a: &str, b: &str) -> Ordering {
    let runs = |s: &str| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for c in s.chars() {
            match out.last_mut() {
                Some(run) if run.chars().all(|r| r.is_ascii_digit()) == c.is_ascii_digit() => {
                    run.push(c);
                }
                _ => out.push(c.to_string()),
            }
        }
        out
    };
    for (x, y) in runs(a).iter().zip(runs(b).iter()) {
        let order = match (x.parse::<u64>(), y.parse::<u64>()) {
            (Ok(x), Ok(y)) => x.cmp(&y),
            _ => x.cmp(y),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    a.len().cmp(&b.len()).then_with(|| a.cmp(b))
}

fn pins_of(format: Format, text: &str) -> Option<Pins> {
    match format {
        Format::Npm => npm(text),
        Format::Pnpm => Some(pnpm(text)),
        Format::Yarn => Some(yarn(text)),
        Format::Bun => bun(text),
        Format::Cargo => Some(cargo(text)),
        Format::Go => Some(go(text)),
    }
}

fn pin(pins: &mut Pins, name: &str, version: &str) {
    let (name, version) = (name.trim(), version.trim());
    if !name.is_empty() && !version.is_empty() {
        pins.entry(name.to_owned())
            .or_default()
            .insert(version.to_owned());
    }
}

/// Splits `name@version`; a scope's `@` at the start is part of the name.
fn at_version(spec: &str) -> Option<(&str, &str)> {
    let at = spec.rfind('@').filter(|&at| at > 0)?;
    Some((&spec[..at], &spec[at + 1..]))
}

/// `package-lock.json`: its `packages` by install path (lockfile 2 and 3), else its nested
/// `dependencies` (lockfile 1).
fn npm(text: &str) -> Option<Pins> {
    let lock: serde_json::Value = serde_json::from_str(text).ok()?;
    let mut pins = Pins::new();
    if let Some(packages) = lock.get("packages").and_then(|p| p.as_object()) {
        for (path, entry) in packages {
            // The project itself, and workspace folders: not installed packages.
            let Some(at) = path.rfind("node_modules/") else {
                continue;
            };
            if entry.get("link").and_then(serde_json::Value::as_bool) == Some(true) {
                continue;
            }
            let name = entry
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or(&path[at + "node_modules/".len()..]);
            if let Some(version) = entry.get("version").and_then(|v| v.as_str()) {
                pin(&mut pins, name, version);
            }
        }
        return Some(pins);
    }
    npm_nested(lock.get("dependencies")?.as_object()?, &mut pins);
    Some(pins)
}

/// Lockfile 1's `dependencies`, each with its own nested inside.
fn npm_nested(deps: &serde_json::Map<String, serde_json::Value>, pins: &mut Pins) {
    for (name, entry) in deps {
        if let Some(version) = entry.get("version").and_then(|v| v.as_str()) {
            pin(pins, name, version);
        }
        if let Some(inner) = entry.get("dependencies").and_then(|d| d.as_object()) {
            npm_nested(inner, pins);
        }
    }
}

/// `pnpm-lock.yaml`: the keys of its `packages` section, `/name/1.0.0` (lockfile 5),
/// `/name@1.0.0` (6) or `name@1.0.0` (9), with any `(peer@1)` or `_peer@1` after the version.
fn pnpm(text: &str) -> Pins {
    let mut pins = Pins::new();
    let mut in_packages = false;
    // Lockfile 5 and older join name and version with a `/`.
    let mut slashed = false;
    for line in text.lines() {
        if let Some(version) = line.strip_prefix("lockfileVersion:") {
            let major = version.trim().trim_matches(|c| c == '\'' || c == '"');
            slashed = major.split('.').next().and_then(|m| m.parse::<u32>().ok()) < Some(6);
        }
        if !line.starts_with(' ') && !line.is_empty() {
            in_packages = line.trim_end() == "packages:";
            continue;
        }
        let Some(key) = line.strip_prefix("  ").filter(|k| !k.starts_with(' ')) else {
            continue;
        };
        let Some(key) = key.trim_end().strip_suffix(':') else {
            continue;
        };
        if !in_packages {
            continue;
        }
        let key = key.trim_matches(|c| c == '\'' || c == '"');
        let key = key.strip_prefix('/').unwrap_or(key);
        if slashed {
            if let Some((name, version)) = key.rsplit_once('/') {
                pin(
                    &mut pins,
                    name,
                    version.split('_').next().unwrap_or(version),
                );
            }
        } else if let Some((name, version)) = at_version(key.split('(').next().unwrap_or(key)) {
            pin(&mut pins, name, version);
        }
    }
    pins
}

/// `yarn.lock`: each entry's first spec names it (`lodash@^4.17.0`, `"lodash@npm:^4.17.0"`), and
/// its `version` line pins it. Workspace and patch entries are the project's own.
fn yarn(text: &str) -> Pins {
    let mut pins = Pins::new();
    let mut name: Option<&str> = None;
    for line in text.lines() {
        if !line.starts_with(' ') {
            name = None;
            let Some(specs) = line.trim_end().strip_suffix(':') else {
                continue;
            };
            if line.starts_with('#') || specs == "__metadata" {
                continue;
            }
            let first = specs.split(", ").next().unwrap_or(specs).trim_matches('"');
            if first.contains("@workspace:") || first.contains("@patch:") {
                continue;
            }
            name = at_version(first).map(|(name, _)| name);
            continue;
        }
        let Some(rest) = line.strip_prefix("  version") else {
            continue;
        };
        if let Some(name) = name.take() {
            let version = rest.trim_start_matches(':').trim().trim_matches('"');
            pin(&mut pins, name, version);
        }
    }
    pins
}

/// `bun.lock`: JSON with trailing commas; each of its `packages` is `["name@1.0.0", …]`.
fn bun(text: &str) -> Option<Pins> {
    let lock: serde_json::Value = serde_json::from_str(&without_trailing_commas(text)).ok()?;
    let mut pins = Pins::new();
    for entry in lock.get("packages")?.as_object()?.values() {
        let Some(spec) = entry.get(0).and_then(|s| s.as_str()) else {
            continue;
        };
        match at_version(spec) {
            Some((_, version)) if version.starts_with("workspace:") => {}
            Some((name, version)) => pin(&mut pins, name, version),
            None => {}
        }
    }
    Some(pins)
}

/// The text with each comma that closes nothing (`[1, 2,]`) taken out, outside strings.
fn without_trailing_commas(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    let chars: Vec<char> = text.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        if in_string {
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
        } else if c == '"' {
            in_string = true;
        } else if c == ',' {
            let next = chars[i + 1..].iter().find(|c| !c.is_whitespace());
            if matches!(next, Some(']' | '}')) {
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// `Cargo.lock`: each `[[package]]`'s `name` and `version`.
fn cargo(text: &str) -> Pins {
    let value = |line: &str, key: &str| -> Option<String> {
        let rest = line.strip_prefix(key)?.trim_start().strip_prefix('=')?;
        Some(rest.trim().trim_matches('"').to_owned())
    };
    let mut pins = Pins::new();
    let mut name: Option<String> = None;
    for line in text.lines() {
        if line.starts_with('[') {
            name = None;
        } else if let Some(n) = value(line, "name") {
            name = Some(n);
        } else if let (Some(n), Some(version)) = (&name, value(line, "version")) {
            pin(&mut pins, n, &version);
        }
    }
    pins
}

/// `go.sum`: each module and version whose source the build uses. Lines for a version's `go.mod`
/// alone are left out: the build reads that version's requirements, not its code.
fn go(text: &str) -> Pins {
    let mut pins = Pins::new();
    for line in text.lines() {
        let mut fields = line.split_whitespace();
        if let (Some(module), Some(version)) = (fields.next(), fields.next()) {
            if !version.ends_with("/go.mod") {
                pin(&mut pins, module, version);
            }
        }
    }
    pins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(path: &str, old: &str, new: &str) -> Changes {
        changes(path, Some(old.as_bytes()), Some(new.as_bytes())).unwrap()
    }

    fn names(packages: &[Package]) -> Vec<&str> {
        packages.iter().map(|p| p.name.as_str()).collect()
    }

    #[test]
    fn a_package_lock_says_what_was_added_removed_and_moved() {
        let old = r#"{"lockfileVersion": 3, "packages": {
            "": {"name": "app", "version": "1.0.0"},
            "node_modules/lodash": {"version": "4.17.20"},
            "node_modules/left-pad": {"version": "1.3.0"},
            "node_modules/react": {"version": "18.2.0"},
            "packages/ui": {"name": "ui", "version": "0.1.0"}
        }}"#;
        let new = r#"{"lockfileVersion": 3, "packages": {
            "": {"name": "app", "version": "1.1.0"},
            "node_modules/lodash": {"version": "4.17.21"},
            "node_modules/react": {"version": "18.2.0"},
            "node_modules/@scope/kit": {"version": "2.0.0"},
            "node_modules/react/node_modules/lodash": {"version": "4.17.9"},
            "node_modules/ui": {"resolved": "packages/ui", "link": true}
        }}"#;
        let changes = summary("web/package-lock.json", old, new);
        assert_eq!(names(&changes.added), ["@scope/kit"]);
        assert_eq!(names(&changes.removed), ["left-pad"]);
        assert_eq!(
            changes.updated,
            [Update {
                name: "lodash".into(),
                from: vec!["4.17.20".into()],
                to: vec!["4.17.9".into(), "4.17.21".into()],
            }]
        );
        assert_eq!(changes.same, 1);
    }

    #[test]
    fn a_first_lockfile_has_every_package_added() {
        let new = "[[package]]\nname = \"serde\"\nversion = \"1.0.0\"\n";
        let changes = changes("Cargo.lock", None, Some(new.as_bytes())).unwrap();
        assert_eq!(names(&changes.added), ["serde"]);
    }

    #[test]
    fn a_version_1_package_lock_is_read_by_its_nested_dependencies() {
        let old = r#"{"lockfileVersion": 1, "dependencies": {"a": {"version": "1.0.0"}}}"#;
        let new = r#"{"lockfileVersion": 1, "dependencies": {"a": {"version": "1.0.0",
            "dependencies": {"b": {"version": "2.0.0"}}}}}"#;
        let changes = summary("package-lock.json", old, new);
        assert_eq!(names(&changes.added), ["b"]);
        assert_eq!(changes.same, 1);
    }

    #[test]
    fn pnpm_keys_of_every_lockfile_version_name_their_package() {
        let old = "lockfileVersion: 5.4\n\npackages:\n\n  /lodash/4.17.20:\n    resolution: {}\n\n  /@babel/core/7.0.0_react@18.2.0:\n    dev: true\n";
        let new = "lockfileVersion: '9.0'\n\nimporters:\n\n  .:\n    dependencies: {}\n\npackages:\n\n  lodash@4.17.21:\n    resolution: {}\n\n  '@babel/core@7.0.0':\n    resolution: {}\n\nsnapshots:\n\n  zod@3.0.0(react@18.2.0):\n    dependencies: {}\n";
        let changes = summary("pnpm-lock.yaml", old, new);
        assert!(changes.added.is_empty() && changes.removed.is_empty());
        assert_eq!(changes.updated.len(), 1);
        assert_eq!(changes.updated[0].name, "lodash");
        assert_eq!(changes.same, 1);
    }

    #[test]
    fn yarn_entries_of_both_formats_name_their_package() {
        let old = "# yarn lockfile v1\n\n\"@babel/core@^7.0.0\", \"@babel/core@^7.1.0\":\n  version \"7.1.0\"\n  resolved \"x\"\n\nlodash@^4.17.0:\n  version \"4.17.20\"\n";
        let new = "__metadata:\n  version: 6\n\n\"@babel/core@npm:^7.0.0, @babel/core@npm:^7.1.0\":\n  version: 7.1.0\n\n\"lodash@npm:^4.17.0\":\n  version: 4.17.21\n\n\"app@workspace:.\":\n  version: 0.0.0-use.local\n";
        let changes = summary("yarn.lock", old, new);
        assert_eq!(changes.updated.len(), 1);
        assert_eq!(changes.updated[0].to, ["4.17.21"]);
        assert_eq!(changes.added, []);
        assert_eq!(changes.same, 1);
    }

    #[test]
    fn a_bun_lock_is_read_with_its_trailing_commas() {
        let old =
            r#"{"lockfileVersion": 1, "packages": {"zod": ["zod@3.0.0", "", {}, "sha512-a",],},}"#;
        let new = r#"{"lockfileVersion": 1, "packages": {
            "zod": ["zod@3.1.0", "", {}, "sha512-b,]"],
            "@types/node": ["@types/node@20.0.0", "", {}, "sha512-c"],
            "app": ["app@workspace:apps/app"],
        },}"#;
        let changes = summary("bun.lock", old, new);
        assert_eq!(names(&changes.added), ["@types/node"]);
        assert_eq!(changes.updated[0].to, ["3.1.0"]);
    }

    #[test]
    fn go_sum_counts_the_modules_the_build_uses() {
        let old = "golang.org/x/net v0.1.0 h1:a=\ngolang.org/x/net v0.1.0/go.mod h1:b=\n";
        let new = "golang.org/x/net v0.2.0 h1:c=\ngolang.org/x/net v0.2.0/go.mod h1:d=\ngolang.org/x/text v0.3.0/go.mod h1:e=\n";
        let changes = summary("go.sum", old, new);
        assert_eq!(changes.added, []);
        assert_eq!(changes.updated[0].from, ["v0.1.0"]);
        assert_eq!(changes.updated[0].to, ["v0.2.0"]);
    }

    #[test]
    fn a_side_that_does_not_read_shows_the_lines_instead() {
        assert_eq!(changes("package-lock.json", Some(b"{"), Some(b"{}")), None);
        assert_eq!(changes("src/main.rs", None, Some(b"fn main() {}")), None);
    }
}
