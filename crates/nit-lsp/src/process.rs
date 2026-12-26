//! The programs nit starts: spawning a server in its own process group, killing it, and asking a program its version.

use std::path::Path;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

use rustix::process::{kill_process_group, Pid, Signal};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{lock, Command, VERSION_DEADLINE};

/// A started server's pipes and what keeps it alive: dropping `guard` stops it.
pub struct Connection {
    pub reader: Box<dyn AsyncRead + Unpin + Send>,
    pub writer: Box<dyn AsyncWrite + Unpin + Send>,
    pub guard: Box<dyn Send + Sync>,
}

/// Starts a server for a checkout: the real one spawns a process, tests replay a transcript.
pub type Connect = Arc<dyn Fn(&Command, &Path) -> std::io::Result<Connection> + Send + Sync>;

/// The real thing: the server in a process group of its own (so its children go with it), its
/// stderr drained so it never blocks writing to it.
#[must_use]
pub fn spawn() -> Connect {
    Arc::new(|command, root| {
        use process_wrap::tokio::{KillOnDrop, ProcessGroup, TokioCommandWrap};
        let mut wrapped = TokioCommandWrap::with_new(&command.program, |c| {
            c.args(&command.args)
                .envs(command.env.iter().map(|(k, v)| (k, v)))
                .current_dir(root)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        });
        wrapped.wrap(ProcessGroup::leader()).wrap(KillOnDrop);
        let mut child = wrapped.spawn()?;
        let (Some(stdin), Some(stdout), Some(stderr)) = (
            child.stdin().take(),
            child.stdout().take(),
            child.stderr().take(),
        ) else {
            return Err(std::io::Error::other("the server's pipes did not open"));
        };
        tokio::spawn(async move {
            let mut stderr = stderr;
            let _ = tokio::io::copy(&mut stderr, &mut tokio::io::sink()).await;
        });
        let pid = child.id();
        if let Some(pid) = pid {
            lock(&RUNNING).push(pid);
        }
        Ok(Connection {
            reader: Box::new(stdout),
            writer: Box::new(stdin),
            guard: Box::new(Killed {
                child: Mutex::new(child),
                pid,
            }),
        })
    })
}

/// Kills the server's whole process group when dropped, waiting for nothing.
pub(super) struct Killed {
    pub(super) child: Mutex<Box<dyn process_wrap::tokio::TokioChildWrapper>>,
    pub(super) pid: Option<u32>,
}

impl Drop for Killed {
    fn drop(&mut self) {
        // Already gone is fine: there is nothing left to stop.
        let _ = lock(&self.child).start_kill();
        if let Some(pid) = self.pid {
            forget(pid);
        }
    }
}

/// Servers and installs running anywhere in this process, so a nit that exits without unwinding
/// (a key press, a restart) still stops them.
pub(super) static RUNNING: Mutex<Vec<u32>> = Mutex::new(Vec::new());

pub(super) fn forget(pid: u32) {
    lock(&RUNNING).retain(|p| *p != pid);
}

/// Kills every language server and install this nit started, and their children: called on the
/// way out.
pub fn stop_all() {
    for pid in std::mem::take(&mut *lock(&RUNNING)) {
        kill_group(pid);
    }
}

/// Kills the process group `pid` leads: its children (tsserver's, say) go with it. Never through
/// the `kill` program: Ubuntu 24.04's reads only the first digit of `kill -KILL -167`, and `-1` is
/// everything you are running.
pub(super) fn kill_group(pid: u32) {
    if let Some(group) = i32::try_from(pid).ok().and_then(Pid::from_raw) {
        let _ = kill_process_group(group, Signal::KILL);
    }
}

/// What a server program says its version is (`--version`), or `None`.
/// A program that hangs is killed after [`VERSION_DEADLINE`].
pub(super) async fn version_of(command: &Command, root: &Path) -> Option<String> {
    let asked = tokio::process::Command::new(&command.program)
        .arg(command.version_arg)
        .envs(command.env.iter().map(|(k, v)| (k, v)))
        .current_dir(root)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    tokio::time::timeout(VERSION_DEADLINE, asked)
        .await
        .ok()?
        .ok()
        .map(|o| {
            // The first line, without the program's own name: "rust-analyzer 1.91.0 (…)" is
            // 1.91.0, "golang.org/x/tools/gopls v0.23.0" is v0.23.0.
            version_in(
                String::from_utf8_lossy(&o.stdout)
                    .lines()
                    .next()
                    .unwrap_or_default(),
            )
        })
        .filter(|v| !v.is_empty())
}

/// The version in a program's `--version` line: its first word that starts with a digit, or a
/// `v` and a digit.
pub(super) fn version_in(line: &str) -> String {
    line.split_whitespace()
        .find(|w| {
            let w = w.strip_prefix('v').unwrap_or(w);
            w.starts_with(|c: char| c.is_ascii_digit())
        })
        .unwrap_or(line.trim())
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn versions_read_from_each_servers_own_wording() {
        assert_eq!(version_in("Version 7.0.2"), "7.0.2");
        assert_eq!(version_in("golang.org/x/tools/gopls v0.23.0"), "v0.23.0");
        assert_eq!(
            version_in("Apple clangd version 21.0.0 (clang-2100.1.1.101)"),
            "21.0.0"
        );
        assert_eq!(
            version_in("rust-analyzer 1.91.0 (f8297e3 2025-10-28)"),
            "1.91.0"
        );
        assert_eq!(version_in("pyright 1.1.400"), "1.1.400");
    }

    #[tokio::test]
    async fn a_server_that_logs_bytes_that_are_not_text_keeps_running() {
        let dir = tempfile::tempdir().unwrap();
        let alive = dir.path().join("alive");
        let script = format!(
            "printf '\\377\\n' >&2; sleep 1; echo still here >&2; touch {}; cat > /dev/null",
            alive.display()
        );
        let logging = Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script],
            version_arg: "--version",
            env: Vec::new(),
        };
        let server = spawn()(&logging, dir.path()).unwrap();
        for _ in 0..100 {
            if alive.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        drop(server);
        assert!(alive.exists(), "the server lived past its log");
    }

    #[tokio::test]
    async fn a_program_that_hangs_on_its_version_is_given_up_on() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let program = dir.path().join("server");
        std::fs::write(&program, "#!/bin/sh\nexec sleep 30\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
        let hang = Command {
            program,
            args: vec![],
            version_arg: "--version",
            env: Vec::new(),
        };
        let version =
            tokio::time::timeout(VERSION_DEADLINE * 2, version_of(&hang, dir.path())).await;
        assert_eq!(version, Ok(None));
    }
}
