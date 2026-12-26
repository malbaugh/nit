//! The Program Resume Protocol (OSC 7577): a terminal that supports it gives each pane a token in
//! `OSC7577_TOKEN`, and a program tells it, signed with that token, how to start it again in that
//! pane after the terminal restarts, crashes or updates. nit says so for `nit --attach`, the run
//! that keeps a pane on a review. The terminal starts it again only if you trust nit there.

use std::io::{IsTerminal, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};

const TOKEN_VAR: &str = "OSC7577_TOKEN";
/// The longest sequence and the most arguments every terminal with the protocol takes.
const MOST_BYTES: usize = 2048;
const MOST_ARGS: usize = 64;

/// This pane's token, taken out of nit's environment by [`take_token`].
static TOKEN: OnceLock<String> = OnceLock::new();
/// Whether this nit told the terminal how to start it again, so leaving has a report to clear.
static REPORTED: AtomicBool = AtomicBool::new(false);

/// What nit tells the terminal.
#[derive(Debug, Clone, Copy)]
pub enum Report<'a> {
    /// Start `argv` in `cwd` to bring the review back.
    Resume { argv: &'a [String], cwd: &'a Path },
    /// There is nothing to bring back: you left.
    Clear,
}

/// Takes the pane's token out of nit's environment, so no process nit starts (git, language
/// servers, scanners, agents, plugins, the daemon) inherits it and can report itself as nit.
/// Called first in `main`, before any thread starts: changing the environment while another
/// thread reads it is undefined behaviour in C.
pub fn take_token() {
    let Some(token) = std::env::var_os(TOKEN_VAR) else {
        return;
    };
    std::env::remove_var(TOKEN_VAR);
    if let Ok(token) = token.into_string() {
        let _ = TOKEN.set(token);
    }
}

/// Tells this pane's terminal to start `argv` in `cwd` again after it restarts.
pub fn report(argv: &[String], cwd: &Path) {
    if emit(&Report::Resume { argv, cwd }) {
        REPORTED.store(true, Ordering::Relaxed);
    }
}

/// Tells the terminal that you left, when nit had told it how to start again.
pub fn clear() {
    if REPORTED.swap(false, Ordering::Relaxed) {
        emit(&Report::Clear);
    }
}

/// The program to start again: as typed when it is a bare name (found on `PATH` then, so an
/// update that moves nit still starts it), else as an absolute path.
#[must_use]
pub fn program(typed: Option<&str>, cwd: &Path) -> String {
    match typed {
        Some(name) if !name.is_empty() && !name.contains('/') && !name.starts_with('-') => {
            name.to_owned()
        }
        Some(path) if path.contains('/') => cwd.join(path).to_string_lossy().into_owned(),
        _ => std::env::current_exe().map_or_else(
            |_| "nit".to_owned(),
            |exe| exe.to_string_lossy().into_owned(),
        ),
    }
}

/// Writes `report` to the terminal: only with a token, and only when stdout is a terminal. A
/// failure is said with `NIT_DEBUG=1` and never stops nit. Whether it was written.
fn emit(report: &Report) -> bool {
    let Some(token) = TOKEN.get() else {
        return false;
    };
    if !std::io::stdout().is_terminal() {
        return false;
    }
    let sent = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/tty")
        .map_err(|e| e.to_string())
        .and_then(|mut tty| send(&mut tty, Some(token.as_str()), report));
    match sent {
        Ok(wrote) => wrote,
        Err(why) => {
            if nit_app::env::debug() {
                nit_app::term::log(
                    &nit_app::term::color::dim(&format!(
                        "The terminal wasn't told how to reopen this review: {why}"
                    )),
                    &[],
                );
            }
            false
        }
    }
}

/// Writes `report` to `out` when there is a token. Whether it wrote.
fn send(out: &mut impl Write, token: Option<&str>, report: &Report) -> Result<bool, String> {
    let Some(token) = token else {
        return Ok(false);
    };
    let time = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let seq = sequence(std::process::id(), time, report, token)?;
    out.write_all(seq.as_bytes())
        .and_then(|()| out.flush())
        .map_err(|e| e.to_string())?;
    Ok(true)
}

/// The escape sequence for `report`, signed with `token`. An error says why the protocol can't
/// carry it: a first argument that is neither a bare name nor an absolute path, a control
/// character, a folder that isn't absolute or UTF-8, or more than every terminal takes.
///
/// # Errors
/// Why the protocol can't carry `report`, said for `NIT_DEBUG=1`.
pub fn sequence(pid: u32, time: u64, report: &Report, token: &str) -> Result<String, String> {
    let mut body = format!("pid={pid}:time={time}");
    match report {
        Report::Resume { argv, cwd } => {
            let first = argv.first().ok_or("no program to start")?;
            let bare = !first.is_empty() && !first.contains('/') && !first.starts_with('-');
            if !bare && !Path::new(first).is_absolute() {
                return Err(format!(
                    "{first} is neither a bare name nor an absolute path"
                ));
            }
            if argv.len() > MOST_ARGS {
                return Err(format!("{} arguments, past {MOST_ARGS}", argv.len()));
            }
            let cwd_text = cwd.to_str().ok_or("the folder's path isn't UTF-8")?;
            if !cwd.is_absolute() {
                return Err(format!("{cwd_text} isn't an absolute path"));
            }
            if argv
                .iter()
                .map(String::as_str)
                .chain([cwd_text])
                .any(|s| s.chars().any(char::is_control))
            {
                return Err("a control character in the command or its folder".into());
            }
            let args: Vec<String> = argv.iter().map(|a| STANDARD.encode(a)).collect();
            body = format!(
                "{body}:argv={}:cwd={}",
                args.join(","),
                STANDARD.encode(cwd_text)
            );
        }
        Report::Clear => body.push_str(":clear=1"),
    }
    let mac = Sha256::digest(format!("{body}:{token}"));
    let seq = format!("\x1b]7577;{body}:mac={mac:x}\x1b\\");
    if seq.len() > MOST_BYTES {
        return Err(format!("{} bytes, past {MOST_BYTES}", seq.len()));
    }
    Ok(seq)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// The token the protocol's own examples use.
    const TOKEN: &str = "dummy-token-replace-me";

    fn sha256_hex(input: &str) -> String {
        use std::fmt::Write as _;
        Sha256::digest(input.as_bytes())
            .iter()
            .fold(String::new(), |mut hex, b| {
                let _ = write!(hex, "{b:02x}");
                hex
            })
    }

    #[test]
    fn a_resume_report_is_its_fields_base64_and_signed_with_the_token() {
        let argv = [
            "nit".to_owned(),
            "fix,ünïcode".to_owned(),
            "--attach".to_owned(),
        ];
        let cwd = Path::new("/home/ana/code/app");
        let seq = sequence(
            74877,
            1_795_543_200,
            &Report::Resume { argv: &argv, cwd },
            TOKEN,
        )
        .unwrap();
        // "nit", "fix,ünïcode" (UTF-8) and "--attach", then the folder: standard base64, padded.
        let body = "pid=74877:time=1795543200:argv=bml0,Zml4LMO8bsOvY29kZQ==,LS1hdHRhY2g=:cwd=L2hvbWUvYW5hL2NvZGUvYXBw";
        let mac = sha256_hex(&format!("{body}:{TOKEN}"));
        assert_eq!(seq, format!("\x1b]7577;{body}:mac={mac}\x1b\\"));
    }

    #[test]
    fn a_clear_report_matches_the_protocols_own_example() {
        let seq = sequence(74877, 1_795_543_200, &Report::Clear, TOKEN).unwrap();
        assert_eq!(
            seq,
            "\x1b]7577;pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93\x1b\\"
        );
    }

    #[test]
    fn what_the_protocol_cant_carry_is_not_sent() {
        let cwd = Path::new("/repo");
        let resume = |argv: &[&str], cwd: &Path| {
            let argv: Vec<String> = argv.iter().map(|&a| a.to_owned()).collect();
            sequence(1, 1, &Report::Resume { argv: &argv, cwd }, TOKEN)
        };
        assert!(
            resume(&["target/debug/nit"], cwd).is_err(),
            "a relative path"
        );
        assert!(resume(&["-nit"], cwd).is_err(), "a name read as a flag");
        assert!(
            resume(&["nit", "a\u{7}b"], cwd).is_err(),
            "a control character"
        );
        assert!(
            resume(&["nit"], Path::new("repo")).is_err(),
            "a relative folder"
        );
        assert!(resume(&["/usr/local/bin/nit"], cwd).is_ok());
    }

    #[test]
    fn nothing_is_written_without_a_token() {
        let argv = ["nit".to_owned(), "--attach".to_owned()];
        let report = Report::Resume {
            argv: &argv,
            cwd: Path::new("/repo"),
        };
        let mut out = Vec::new();
        assert_eq!(send(&mut out, None, &report), Ok(false));
        assert_eq!(out, b"");
        assert_eq!(send(&mut out, Some(TOKEN), &report), Ok(true));
        assert!(out.starts_with(b"\x1b]7577;pid="));
    }

    #[test]
    fn the_program_is_a_bare_name_or_an_absolute_path() {
        let cwd = Path::new("/repo");
        assert_eq!(program(Some("nit"), cwd), "nit");
        assert_eq!(program(Some("/opt/bin/nit"), cwd), "/opt/bin/nit");
        assert_eq!(
            program(Some("target/debug/nit"), cwd),
            "/repo/target/debug/nit"
        );
    }

    /// The child side of [`children_start_without_the_token`]: takes the token as `main` does, then
    /// starts a shell that says whether it got one. Does nothing in an ordinary run.
    #[test]
    fn token_child() {
        if std::env::var_os("NIT_RESUME_TEST_CHILD").is_none() {
            return;
        }
        take_token();
        let shell = Command::new("sh")
            .args(["-c", "printf %s \"${OSC7577_TOKEN-none}\""])
            .output()
            .unwrap();
        println!(
            "kept={} child={}",
            super::TOKEN.get().map_or("none", String::as_str),
            String::from_utf8_lossy(&shell.stdout)
        );
    }

    /// Run in its own process: taking the token changes the environment, which no test that
    /// shares a process with others may do.
    #[test]
    fn children_start_without_the_token() {
        let run = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "resume::tests::token_child",
                "--nocapture",
                "--test-threads=1",
            ])
            .env("NIT_RESUME_TEST_CHILD", "1")
            .env(TOKEN_VAR, "pane-token-0123456789abcdef")
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&run.stdout);
        assert!(
            said.contains("kept=pane-token-0123456789abcdef child=none"),
            "{said}"
        );
    }
}
