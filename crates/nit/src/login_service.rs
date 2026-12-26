//! nit's login service: `nit daemon --service` started when you log in, by launchd on a Mac and
//! by systemd's user manager elsewhere. `nit service install` and `uninstall`, and Settings' Start
//! at login.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::link::stop_and_wait;
use crate::this_nit::{files, VERSION};
use nit_app::error::explained;
use nit_app::store::{home, private_data_dir};
use nit_app::term::{self, color as c};
use nit_app::text::escape_markup;

const LABEL: &str = "com.sidwebworks.nit";
const UNIT: &str = "nit.service";

/// What starts nit at login.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manager {
    Launchd,
    Systemd,
}

/// What the service runs: this nit, with your shell's `PATH` (so it finds git, the agents and the
/// language servers) and the variables that keep this nit apart (`nit_app::env::KEPT`).
pub struct Service<'a> {
    pub exe: &'a Path,
    pub path: &'a str,
    pub kept: &'a [(&'static str, String)],
    pub log: &'a Path,
}

impl Manager {
    #[must_use]
    pub fn here() -> Self {
        if cfg!(target_os = "macos") {
            Self::Launchd
        } else {
            Self::Systemd
        }
    }

    /// Whether it runs on this machine: launchd always does, systemd only where it booted it.
    #[must_use]
    pub fn available(self) -> bool {
        match self {
            Self::Launchd => true,
            Self::Systemd => Path::new("/run/systemd/system").exists(),
        }
    }

    fn file(self) -> PathBuf {
        match self {
            Self::Launchd => home().join(format!("Library/LaunchAgents/{LABEL}.plist")),
            Self::Systemd => nit_app::env::config_home().join(format!("systemd/user/{UNIT}")),
        }
    }

    /// The service's file as this manager reads it.
    #[must_use]
    pub fn definition(self, service: &Service) -> String {
        let log = service.log.display().to_string();
        match self {
            Self::Launchd => {
                let data = service.kept.iter().fold(String::new(), |mut data, (k, v)| {
                    let _ = write!(data, "<key>{k}</key><string>{}</string>", escape_markup(v));
                    data
                });
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{LABEL}</string>
  <key>ProgramArguments</key>
  <array><string>{}</string><string>daemon</string><string>--service</string></array>
  <key>RunAtLoad</key><true/>
  <key>EnvironmentVariables</key>
  <dict><key>PATH</key><string>{}</string>{data}</dict>
  <key>StandardOutPath</key><string>{}</string>
  <key>StandardErrorPath</key><string>{}</string>
</dict>
</plist>
"#,
                    escape_markup(&service.exe.display().to_string()),
                    escape_markup(service.path),
                    escape_markup(&log),
                    escape_markup(&log),
                )
            }
            Self::Systemd => {
                let data = service.kept.iter().fold(String::new(), |mut data, (k, v)| {
                    let _ = writeln!(data, "Environment=\"{k}={v}\"");
                    data
                });
                format!(
                    "[Unit]\nDescription=nit, keyboard-first code review\n\n[Service]\nExecStart=\"{}\" daemon --service\nEnvironment=\"PATH={}\"\n{data}StandardOutput=append:{log}\nStandardError=append:{log}\n\n[Install]\nWantedBy=default.target\n",
                    service.exe.display(),
                    service.path,
                )
            }
        }
    }

    /// Has the manager start the service at login, and now too when `now`. launchd reads its
    /// folder at login by itself; systemd has to be told.
    async fn load(self, file: &Path, now: bool) -> Result<(), String> {
        match self {
            Self::Launchd if now => {
                let domain = format!("gui/{}", uid().await);
                let _ = run("launchctl", &["bootout", &format!("{domain}/{LABEL}")]).await;
                run(
                    "launchctl",
                    &["bootstrap", &domain, &file.display().to_string()],
                )
                .await
            }
            Self::Launchd => Ok(()),
            Self::Systemd => {
                run("systemctl", &["--user", "daemon-reload"]).await?;
                let enable = if now {
                    &["--user", "enable", "--now", UNIT][..]
                } else {
                    &["--user", "enable", UNIT][..]
                };
                run("systemctl", enable).await
            }
        }
    }

    /// Has the manager no longer start the service, and stop it now too when `now`.
    async fn unload(self, now: bool) {
        match self {
            Self::Launchd if now => {
                let _ = run(
                    "launchctl",
                    &["bootout", &format!("gui/{}/{LABEL}", uid().await)],
                )
                .await;
            }
            Self::Launchd => {}
            Self::Systemd => {
                let disable = if now {
                    &["--user", "disable", "--now", UNIT][..]
                } else {
                    &["--user", "disable", UNIT][..]
                };
                let _ = run("systemctl", disable).await;
            }
        }
    }

    /// Tells the manager its files changed.
    async fn reread(self) {
        if self == Self::Systemd {
            let _ = run("systemctl", &["--user", "daemon-reload"]).await;
        }
    }
}

async fn run(program: &str, args: &[&str]) -> Result<(), String> {
    let out = tokio::process::Command::new(program)
        .args(args)
        .output()
        .await
        .map_err(|e| format!("{program}: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_owned())
    }
}

async fn uid() -> String {
    tokio::process::Command::new("id")
        .arg("-u")
        .output()
        .await
        .map_or_default(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned())
}

/// Whether nit is set to start at login: the service's file is there.
#[must_use]
pub fn installed() -> bool {
    Manager::here().file().exists()
}

/// Writes the service's file for this nit, with `path` as its `PATH`.
fn write(manager: Manager, path: &str) -> anyhow::Result<PathBuf> {
    let file = manager.file();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    private_data_dir()?;
    let exe = std::env::current_exe()?;
    let kept = nit_app::env::kept();
    let service = Service {
        exe: &exe,
        path,
        kept: &kept,
        log: &files().log,
    };
    std::fs::write(&file, manager.definition(&service))?;
    Ok(file)
}

/// `nit service install`: nit starts at login and stays up until `nit stop`.
///
/// # Errors
/// Explained, when the service can't be written or loaded.
pub async fn install() -> anyhow::Result<()> {
    term::header(VERSION);
    let manager = Manager::here();
    let file = write(manager, &std::env::var("PATH").unwrap_or_default())?;
    // The service's daemon takes over from one started here.
    stop_and_wait().await;
    if let Err(e) = manager.load(&file, true).await {
        return Err(explained(
            "Couldn't start nit's login service",
            Some(e),
            format!("The service file is {}.", term::tilde(&file)),
        ));
    }
    term::print(&format!(
        "  {} nit starts at login {}",
        c::green("✓"),
        c::dim(&format!("· {}", term::tilde(&file)))
    ));
    term::print(&c::dim("  nit service uninstall undoes it."));
    term::print("");
    Ok(())
}

/// Start at login, turned on or off from the page. The nit that is running stays, since it is the
/// one serving the page that asked; `nit service install` and `uninstall` are the ones that also
/// start and stop it now.
///
/// # Errors
/// When the service file can't be written or removed, or the manager won't take it.
pub async fn set(on: bool) -> anyhow::Result<()> {
    let manager = Manager::here();
    if on {
        let file = write(manager, &crate::link::shell_path())?;
        manager
            .load(&file, false)
            .await
            .map_err(anyhow::Error::msg)?;
    } else {
        remove(manager, false).await?;
    }
    Ok(())
}

/// `nit service uninstall`.
///
/// # Errors
/// When the service file can't be removed.
pub async fn uninstall() -> anyhow::Result<()> {
    term::header(VERSION);
    term::print(&if remove_now().await? {
        format!("  {} nit no longer starts at login", c::green("✓"))
    } else {
        c::dim("  nit wasn't set to start at login")
    });
    term::print("");
    Ok(())
}

/// Stops and deletes the login service; false when there was none.
///
/// # Errors
/// When the file is there but can't be deleted.
pub async fn remove_now() -> anyhow::Result<bool> {
    remove(Manager::here(), true).await
}

async fn remove(manager: Manager, now: bool) -> anyhow::Result<bool> {
    let file = manager.file();
    if !file.exists() {
        return Ok(false);
    }
    manager.unload(now).await;
    std::fs::remove_file(&file)?;
    manager.reread().await;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_service_runs_this_nit_with_this_path_and_every_kept_variable_escaped() {
        let kept: Vec<(&'static str, String)> = nit_app::env::KEPT
            .iter()
            .map(|&k| (k, format!("/tmp/{k}")))
            .collect();
        let service = Service {
            exe: Path::new("/opt/a&b/nit"),
            path: "/usr/bin:/opt/<x>",
            kept: &kept,
            log: Path::new("/tmp/nit.log"),
        };
        for manager in [Manager::Launchd, Manager::Systemd] {
            let text = manager.definition(&service);
            assert!(
                text.contains("daemon") && text.contains("--service"),
                "{text}"
            );
            for k in nit_app::env::KEPT {
                assert!(
                    text.contains(k) && text.contains(&format!("/tmp/{k}")),
                    "{manager:?}: {k}"
                );
            }
        }
        let plist = Manager::Launchd.definition(&service);
        assert!(
            plist.contains("/opt/a&amp;b/nit") && plist.contains("/opt/&lt;x&gt;"),
            "{plist}"
        );
        let unit = Manager::Systemd.definition(&service);
        assert!(
            unit.contains("ExecStart=\"/opt/a&b/nit\" daemon --service"),
            "{unit}"
        );
        assert!(
            unit.contains("Environment=\"NIT_PORT=/tmp/NIT_PORT\""),
            "{unit}"
        );
    }
}
