//! `nit update`: installs the newest release the way this nit was installed, and restarts the
//! server onto it.

use super::{interactive, mb, say};
use crate::app::release::{self, install, Kind};
use crate::this_nit::VERSION;
use nit_app::error::explained;
use nit_app::term::{self, color as c};

/// `nit update`: the newest release, installed the way this nit was, then the server restarted
/// onto it.
///
/// # Errors
/// With an explained failure.
pub async fn run() -> anyhow::Result<()> {
    term::header(VERSION);
    let i = install();
    if i.kind == Kind::Source {
        return Err(explained(
            "This nit runs from source",
            Some(format!(
                "{} isn't an installed release.",
                term::tilde(&i.path)
            )),
            "Update it with git pull, or install a release: brew install sidwebworks/tap/nit",
        ));
    }
    let l = term::task("Checking for a newer nit", release::latest(0), |r| {
        r.as_ref()
            .map_or_else(|| "Checked".into(), |r| format!("Latest is {}", r.version))
    })
    .await;
    let Some(l) = l else {
        return Err(explained(
            "Couldn't reach GitHub",
            Some("nit checks its releases there.".into()),
            "Check your connection and try again.",
        ));
    };
    if !release::newer(&l.version, VERSION) {
        say(&format!(
            "\n  {} nit {VERSION} is the latest\n",
            c::green("✓")
        ));
        return Ok(());
    }
    let next = if i.kind == Kind::Brew {
        say(&format!("  {}\n", c::dim("· through Homebrew")));
        if !interactive("brew", &["upgrade", "sidwebworks/tap/nit"]).await {
            return Err(explained(
                "Homebrew couldn't upgrade nit",
                None,
                "Try it yourself: brew upgrade sidwebworks/tap/nit",
            ));
        }
        release::brew_bin(&i.path)
    } else {
        let label = format!("Installing {}", l.version);
        let note = |_: &str, got: u64, total: u64| {
            term::note(&if total > 0 {
                format!("{} of {}", mb(got), mb(total))
            } else {
                mb(got)
            });
        };
        term::try_task(
            &label,
            release::replace_binary(&i.path, &l.version, &note),
            |()| label.clone(),
        )
        .await?;
        i.path.clone()
    };
    // The server from before the update stops, and the new one starts in its place. Only now that
    // the new nit is in: a failed download leaves the old server running.
    term::try_task(
        "Restarting nit's server",
        crate::link::restart_after_update(&next),
        |replaced| {
            if *replaced {
                format!("nit {} is serving", l.version)
            } else {
                "No server was running".into()
            }
        },
    )
    .await?;
    say(&format!(
        "\n  {} Updated nit {} → {}\n",
        c::green("✓"),
        c::dim(VERSION),
        c::bold(&l.version)
    ));
    Ok(())
}
