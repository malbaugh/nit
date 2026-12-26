//! `nit [target]`: finds the daemon or starts it in the background, asks it to open a review,
//! opens the browser and leaves; with `--attach` it stays, showing the daemon's log. And `nit stop`
//! and `nit logs`.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::time::Duration;

use crate::app::release;
use crate::link::{
    self, answered, connect_or_start, keep_shell_path, stop_and_wait, About, Opened, Request,
};
use crate::opener::{open_url, Opened as Browser};
use crate::resume;
use crate::this_nit::{files, VERSION};
use nit_app::error::explained;
use nit_app::term::{self, color as c};

/// When nit couldn't open the browser: the sign-in link to open by hand, and what it does.
fn print_link(link: &str) {
    term::print(&format!("  {}  {}", c::green("➜"), c::cyan(link)));
    term::print(&c::dim(
        "     Open it to sign this browser in: it works once, within two minutes.",
    ));
    term::print("");
}

/// `nit [target]`: opens the review in the daemon and the browser.
///
/// # Errors
/// Explained, when the review can't be opened.
pub async fn review(target: Option<String>, attach: bool, debug: bool) -> anyhow::Result<()> {
    let cwd = std::env::current_dir()?;
    // Said here, before any server starts for nothing.
    if nit_repo::git::repo_root(&cwd).await.is_none() {
        return Err(explained(
            "This isn't a git repository",
            Some(format!("{} isn't inside one.", term::tilde(&cwd))),
            "Run nit from inside the repository you want to review.",
        ));
    }
    if std::io::IsTerminal::is_terminal(&std::io::stdin()) {
        keep_shell_path();
    }
    term::try_task("Starting nit", connect_or_start(), |(_, started)| {
        if *started {
            "Started nit in the background".into()
        } else {
            "nit is running".into()
        }
    })
    .await?;
    let opening = async {
        let reply = open(&cwd, target.as_deref()).await?;
        // A tab that already shows this review is kept: running nit again in the same repository
        // doesn't pile up tabs. `nit --attach` and `o` open one all the same.
        let showing = reply.review.summary.pages > 0;
        // The page loads while the diff is read and counted for the terminal.
        let browser = async { showing || open_url(&reply.review.link).await == Browser::Launched };
        let about = Request::About {
            id: reply.review.id.clone(),
            behind: reply.behind.clone(),
        };
        let (opened, about) = tokio::join!(browser, answered::<About>(&about));
        Ok::<_, anyhow::Error>((reply.review, about?, showing, opened))
    };
    let (review, about, showing, opened) =
        term::try_task("Opening the review", opening, |(review, about, ..)| {
            let base = &review.summary.base;
            match about.files {
                0 => format!("No changes against {base} yet"),
                1 => format!("1 file changed against {base}"),
                n => format!("{n} files changed against {base}"),
            }
        })
        .await?;
    let summary = &review.summary;
    let count = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
    term::banner(&term::Banner {
        title: summary.title.as_deref(),
        pr: summary.pr,
        branch: &summary.branch,
        base: &summary.base,
        files: about.files,
        add: count(about.add),
        del: count(about.del),
        url: &review.url,
        root: &summary.folder,
    });
    if !opened {
        print_link(&review.link);
    } else if showing {
        term::log(
            &c::dim("Already open in your browser: nit kept that tab and didn't open another."),
            &[],
        );
    }
    for (line, detail) in &about.notices {
        term::log(line, detail);
    }
    if let Some(v) = release::update_notice() {
        term::log(
            &format!(
                "{} nit {v} is out {}",
                c::cyan("↑"),
                c::dim(&format!("(you have {VERSION}) · run nit update"))
            ),
            &[],
        );
    }
    if attach {
        return attach_to(&cwd, target, debug).await;
    }
    term::print(&c::dim(
        "  nit keeps serving in the background. nit --attach shows its log, nit stop stops it.",
    ));
    term::print("");
    Ok(())
}

/// [`open`], said in the terminal as it goes.
async fn again(cwd: &Path, target: Option<&str>) -> anyhow::Result<Opened> {
    let opening = open(cwd, target);
    term::try_task("Opening the review", opening, |_| {
        "Opened the review".into()
    })
    .await
}

/// Asks the daemon to open the review `nit [target]` in `cwd` means.
async fn open(cwd: &Path, target: Option<&str>) -> anyhow::Result<Opened> {
    answered(&Request::Open {
        cwd: cwd.to_owned(),
        arg: target.map(str::to_owned),
        pr: nit_app::env::pr(),
        checkout: nit_app::env::commands_checkout(),
    })
    .await
}

/// Keeps this terminal: the daemon's log as it's written, and `o` to open the review again, `r`
/// to restart the daemon (the tab reconnects), `q` to leave it running. With `debug` the daemon
/// says more while this terminal watches (`nit --debug`), and stops when it leaves.
async fn attach_to(cwd: &Path, target: Option<String>, debug: bool) -> anyhow::Result<()> {
    resume::report(&resume_argv(cwd, target.as_deref(), debug), cwd);
    let (keys, mut pressed) = tokio::sync::mpsc::unbounded_channel::<char>();
    let key = |key: char, label: &'static str| {
        let keys = keys.clone();
        term::Key {
            key,
            label,
            run: Box::new(move || {
                let _ = keys.send(key);
            }),
        }
    };
    term::keys(vec![
        key('o', "open"),
        key('r', "restart"),
        key('q', "leave it running"),
    ]);
    set_debug(debug).await;
    tokio::spawn(follow(true));
    loop {
        tokio::select! {
            Some(k) = pressed.recv() => match k {
                'o' => {
                    let link = again(cwd, target.as_deref()).await?.review.link;
                    if open_url(&link).await != Browser::Launched {
                        print_link(&link);
                    }
                }
                'r' => {
                    link::restart().await?;
                    // Open again, so the tab's next request finds it ready.
                    again(cwd, target.as_deref()).await?;
                    // A new server starts quiet.
                    set_debug(debug).await;
                }
                'q' => leave(debug).await,
                _ => {}
            },
            _ = tokio::signal::ctrl_c() => leave(debug).await,
        }
    }
}

/// Has the daemon say more for `nit --debug`, or stop. A daemon that doesn't answer has nothing to stop.
async fn set_debug(on: bool) {
    if on || DEBUGGING.swap(false, std::sync::atomic::Ordering::SeqCst) {
        DEBUGGING.store(on, std::sync::atomic::Ordering::SeqCst);
        let _ = answered::<serde::de::IgnoredAny>(&Request::Debug { on }).await;
    }
}

/// Whether this terminal turned the daemon's debug output on.
static DEBUGGING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Leaves the daemon running, quiet again if this terminal made it talk. You left, so the
/// terminal no longer reopens the review when it restarts.
async fn leave(debug: bool) -> ! {
    resume::clear();
    if debug {
        set_debug(false).await;
    }
    term::exit(0)
}

/// What reopens this review in this terminal after it restarts: this nit, the same target, and
/// `--debug` or `--attach`. Nothing else nit takes changes the review.
fn resume_argv(cwd: &Path, target: Option<&str>, debug: bool) -> Vec<String> {
    let typed = std::env::args().next();
    let mut argv = vec![resume::program(typed.as_deref(), cwd)];
    argv.extend(target.map(str::to_owned));
    argv.push(if debug { "--debug" } else { "--attach" }.to_owned());
    argv
}

/// Prints the log as it grows; from its end when `from_end`, else all of it first.
async fn follow(from_end: bool) {
    let path = files().log;
    let mut at = if from_end {
        std::fs::metadata(&path).map_or(0, |m| m.len())
    } else {
        0
    };
    let mut tick = tokio::time::interval(Duration::from_millis(250));
    let mut partial = String::new();
    loop {
        tick.tick().await;
        let Ok(mut file) = std::fs::File::open(&path) else {
            continue;
        };
        let len = file.metadata().map_or(0, |m| m.len());
        // Rotated or cleared: start over.
        if len < at {
            at = 0;
        }
        if len == at || file.seek(SeekFrom::Start(at)).is_err() {
            continue;
        }
        let mut new = String::new();
        if file.read_to_string(&mut new).is_err() {
            continue;
        }
        at = len;
        partial.push_str(&new);
        while let Some(end) = partial.find('\n') {
            term::print(&partial[..end]);
            partial.drain(..=end);
        }
    }
}

/// `nit stop`.
///
/// # Errors
/// Never; the result keeps the commands alike.
pub async fn stop() -> anyhow::Result<()> {
    term::header(VERSION);
    term::task("Stopping nit", stop_and_wait(), |stopped| {
        if *stopped {
            "Stopped nit".into()
        } else {
            "nit isn't running".into()
        }
    })
    .await;
    term::print("");
    Ok(())
}

/// `nit logs`, and `nit logs -f` to keep following.
///
/// # Errors
/// Never; there may just be no log yet.
pub async fn logs(follow_on: bool) -> anyhow::Result<()> {
    let path = files().log;
    if !path.exists() {
        term::print(&c::dim(&format!(
            "  No log yet: nit writes {} once it runs.",
            term::tilde(&path)
        )));
        return Ok(());
    }
    if follow_on {
        follow(false).await;
    }
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    print!("{text}");
    Ok(())
}
