//! The security scanners nit knows by name: for each, the program found on your PATH, the
//! command line that makes it print SARIF, and how to get it when it isn't installed. A scanner
//! nit doesn't know comes from a plugin of yours (`nit_plugins::Scanner`), never from a
//! repository's files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex};

use serde_json::Value;

use nit_app::conf::settings::Security;
use nit_app::types::SecurityLevel;

/// One scanner nit knows.
pub(crate) struct Known {
    /// Its key under `[security]`, and the id its findings name.
    pub id: &'static str,
    pub name: &'static str,
    /// The program, by its name on your PATH.
    pub program: &'static str,
    /// What it looks for, in a few words.
    pub about: &'static str,
    /// The command that installs it on this system; none where it has no one command, and its
    /// guide says how.
    pub install: Option<&'static str>,
    /// Where its own install guide is.
    pub link: &'static str,
    /// Its arguments, for the settings and the checkout: it prints SARIF on its output.
    pub args: fn(&Security, &Path) -> Vec<String>,
    /// Exit codes that, with nothing printed, mean it found nothing to scan.
    pub nothing_to_scan: &'static [i32],
}

/// Every scanner nit knows, in the order Settings lists them.
pub(crate) const KNOWN: &[Known] = &[
    Known {
        id: "trivy",
        name: "Trivy",
        program: "trivy",
        about: "Vulnerable dependencies, secrets and misconfigurations. Your trivy.yaml and .trivyignore apply.",
        install: if cfg!(target_os = "macos") {
            Some("brew install trivy")
        } else {
            Some("curl -sfL https://raw.githubusercontent.com/aquasecurity/trivy/main/contrib/install.sh | sudo sh -s -- -b /usr/local/bin")
        },
        link: "https://trivy.dev/docs/latest/getting-started/installation/",
        args: trivy_args,
        nothing_to_scan: &[],
    },
    Known {
        id: "semgrep",
        name: "Semgrep",
        program: "semgrep",
        about: "Insecure code, by your .semgrep.yml or Semgrep's default rules.",
        install: if cfg!(target_os = "macos") {
            Some("brew install semgrep")
        } else {
            Some("pipx install semgrep")
        },
        link: "https://semgrep.dev/docs/getting-started/quickstart",
        args: semgrep_args,
        nothing_to_scan: &[],
    },
    Known {
        id: "osv-scanner",
        name: "OSV-Scanner",
        program: "osv-scanner",
        about: "Dependencies with known vulnerabilities, from your lockfiles.",
        install: if cfg!(target_os = "macos") {
            Some("brew install osv-scanner")
        } else {
            Some("go install github.com/google/osv-scanner/v2/cmd/osv-scanner@latest")
        },
        link: "https://google.github.io/osv-scanner/installation/",
        args: osv_args,
        // No lockfile to read.
        nothing_to_scan: &[128],
    },
    Known {
        id: "gitleaks",
        name: "Gitleaks",
        program: "gitleaks",
        about: "Secrets in the code. Your .gitleaks.toml and .gitleaksignore apply.",
        install: if cfg!(target_os = "macos") {
            Some("brew install gitleaks")
        } else {
            None
        },
        link: "https://github.com/gitleaks/gitleaks#installing",
        args: gitleaks_args,
        nothing_to_scan: &[],
    },
    Known {
        id: "grype",
        name: "Grype",
        program: "grype",
        about: "Dependencies with known vulnerabilities.",
        install: if cfg!(target_os = "macos") {
            Some("brew install grype")
        } else {
            Some("curl -sSfL https://get.anchore.io/grype | sudo sh -s -- -b /usr/local/bin")
        },
        link: "https://github.com/anchore/grype#installation",
        args: grype_args,
        nothing_to_scan: &[],
    },
    Known {
        id: "snyk",
        name: "Snyk",
        program: "snyk",
        about: "Dependencies with known vulnerabilities, by your Snyk account.",
        install: Some("npm install -g snyk"),
        link: "https://docs.snyk.io/snyk-cli/install-or-update-the-snyk-cli",
        args: snyk_args,
        nothing_to_scan: &[],
    },
];

fn words(w: &[&str]) -> Vec<String> {
    w.iter().map(|s| (*s).to_owned()).collect()
}

fn osv_args(_: &Security, _: &Path) -> Vec<String> {
    words(&["scan", "source", "--format", "sarif", "--recursive", "."])
}

/// Gitleaks on the checkout's files, its report on its output, the secrets themselves left out.
fn gitleaks_args(_: &Security, _: &Path) -> Vec<String> {
    words(&[
        "dir",
        "--report-format",
        "sarif",
        "--report-path",
        "-",
        "--exit-code",
        "0",
        "--no-banner",
        "--redact",
        "--log-level",
        "error",
        ".",
    ])
}

fn grype_args(_: &Security, _: &Path) -> Vec<String> {
    words(&["dir:.", "--output", "sarif", "--quiet"])
}

fn snyk_args(_: &Security, _: &Path) -> Vec<String> {
    words(&["test", "--sarif"])
}

/// `trivy fs`, for what `[security.trivy]` asks it to look for, at `[security] severity`.
fn trivy_args(security: &Security, _: &Path) -> Vec<String> {
    let lowest = SecurityLevel::from(security.severity);
    let scanners: Vec<&str> = security.trivy.scanners.iter().map(|s| s.name()).collect();
    let severities: Vec<&str> = SecurityLevel::ALL
        .iter()
        .filter(|l| **l <= lowest)
        .map(|l| l.name())
        .collect();
    let mut args = words(&["fs", "--format", "sarif", "--quiet"]);
    args.extend([
        "--scanners".into(),
        scanners.join(","),
        "--severity".into(),
        severities.join(","),
        ".".into(),
    ]);
    args
}

/// Semgrep with the repository's own rules when it has them, else its default rule set. Its
/// metrics stay off: `--config auto` would need them on.
fn semgrep_args(_: &Security, root: &Path) -> Vec<String> {
    let own = [".semgrep.yml", ".semgrep.yaml", ".semgrep"]
        .into_iter()
        .find(|f| root.join(f).exists());
    let mut args = words(&["scan", "--sarif", "--quiet", "--metrics=off", "--config"]);
    args.push(own.unwrap_or("p/default").to_owned());
    args.push(".".into());
    args
}

/// Whether `id` is off for a reason the settings give: Trivy with nothing to look for.
pub(crate) fn has_nothing_to_do(id: &str, security: &Security) -> bool {
    id == "trivy" && security.trivy.scanners.is_empty()
}

/// Trivy needs its vulnerability database to scan dependencies: a large first download, which
/// you're asked about first. Its other downloads are small, and aren't.
pub(crate) fn needs_database(id: &str, security: &Security) -> bool {
    id == "trivy"
        && security
            .trivy
            .scanners
            .contains(&nit_app::conf::settings::TrivyScanner::Vuln)
}

/// A program by its full path, or by its name on your PATH.
pub(crate) fn find(program: &str) -> Option<PathBuf> {
    if program.contains('/') {
        let path = PathBuf::from(program);
        return path.is_file().then_some(path);
    }
    nit_app::env::on_path(program)
}

/// The worktrees whose Trivy is known to have its database: it's asked only until it has. By
/// worktree, as a repository's `trivy.yaml` can give Trivy its own cache folder.
static HAS_DATABASE: LazyLock<Mutex<HashSet<PathBuf>>> = LazyLock::new(Mutex::default);

/// Whether Trivy (`program`) has its vulnerability database, by its own word (`trivy version`)
/// in `root`.
pub(crate) async fn has_database(program: &Path, root: &Path) -> bool {
    if nit_app::sync::lock(&HAS_DATABASE).contains(root) {
        return true;
    }
    let asked = tokio::process::Command::new(program)
        .args(["version", "--format", "json"])
        .current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let said = match tokio::time::timeout(std::time::Duration::from_secs(15), asked).await {
        Ok(Ok(out)) => String::from_utf8_lossy(&out.stdout).into_owned(),
        _ => String::new(),
    };
    let has = downloaded(&said);
    if has {
        nit_app::sync::lock(&HAS_DATABASE).insert(root.to_path_buf());
    }
    has
}

/// Whether `trivy version --format json` names a vulnerability database. An answer nit can't read
/// counts as yes: Trivy then scans, and says itself what's wrong.
pub(crate) fn downloaded(version: &str) -> bool {
    serde_json::from_str::<Value>(version.trim()).map_or(true, |said| {
        said.get("VulnerabilityDB").is_some_and(|db| !db.is_null())
    })
}
