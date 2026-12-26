//! `nit license`: the edition and key on this device, and activating or freeing it.

use super::{ago, dot, row, say};
use crate::this_nit::VERSION;
use nit_app::error::NitError;
use nit_app::license;
use nit_app::term::{self, color as c};

/// The edition as `nit license status` shows it: the value and the detail beside it.
fn edition_line(edition: &license::Edition) -> (String, String) {
    use license::{Edition, Locked, ProReason};
    match edition {
        Edition::Pro(ProReason::Key {
            plan, checked_at, ..
        }) => (
            format!(
                "{} Pro {}",
                dot("green"),
                c::dim(match plan.as_str() {
                    "year" => "· yearly subscription",
                    "lifetime" => "· lifetime key",
                    "shared" => "· shared key",
                    _ => "· licence key",
                })
            ),
            format!("checked {}", ago(*checked_at)),
        ),
        Edition::Pro(ProReason::Kept { ended_at, .. }) => (
            format!("{} Pro {}", dot("green"), c::dim("· this version is yours to keep")),
            format!(
                "the subscription ended {}; versions released after it need it again",
                ago(*ended_at)
            ),
        ),
        Edition::Pro(ProReason::Local) => (
            format!("{} Pro {}", dot("green"), c::dim("· a build of your own")),
            "no licence key is needed in a nit you built; a release asks for one".into(),
        ),
        Edition::Community(locked) => (
            format!("{} Community", dot("yellow")),
            match locked {
                Locked::NoKey => {
                    "no licence key: start the free trial to get one, then nit license activate <key>"
                        .into()
                }
                Locked::KeyInvalid => "the licence key is no longer valid".into(),
                Locked::UpdatesEnded { ended_at } => format!(
                    "the subscription ended {}, before this version came out; the versions from before keep AI",
                    ago(*ended_at)
                ),
                Locked::Offline { .. } => "no answer from Dodo Payments for 14 days".into(),
                Locked::Unchecked => "waiting to check the key with Dodo Payments".into(),
                Locked::ClockBack => {
                    "this machine's clock went back since the key was checked: set it right, or nit license to check again"
                        .into()
                }
            },
        ),
    }
}

/// A key as it is shown: its last four characters.
fn masked(key: &str) -> String {
    format!("•••• {}", license::last4(key))
}

/// `nit license`, `nit license activate <key>`, `nit license deactivate`.
///
/// # Errors
/// Explained, when the key can't be activated or the device freed.
pub async fn run(action: crate::cli::License) -> anyhow::Result<()> {
    use crate::cli::License as Action;
    term::header(VERSION);
    let license = license::License::new(std::sync::Arc::new(nit_app::store::Store::open("")?));
    match action {
        Action::Status => {
            // Asked for, so Dodo is asked now: a subscription renewed or ended since the daily
            // check shows as it is.
            license.validate(true).await;
            let (edition, detail) = edition_line(&license.edition());
            row("Edition", &edition, &detail);
            match license.activation() {
                Some(key) => row(
                    "Key",
                    &masked(&key.key),
                    &format!("{} · {}", key.product, license::device_label()),
                ),
                None => row("Key", &c::dim("none"), "nit license activate <key>"),
            }
            say("");
        }
        Action::Activate(key) => {
            let activated = term::try_task("Activating your key", license.activate(&key), |a| {
                format!("Activated {}", a.product)
            })
            .await;
            let activated = activated.map_err(|e| {
                let hint = match e {
                    license::ActivateError::Unreachable(_) => {
                        "Check your connection and try again."
                    }
                    _ => "nit license status shows where things stand.",
                };
                NitError::new(
                    "Couldn't activate the key",
                    Some(e.to_string()),
                    Some(hint.into()),
                )
            })?;
            say(&format!(
                "\n  {} nit Pro is on {}\n",
                c::green("✓"),
                c::dim(&format!(
                    "· {} · {}",
                    masked(&activated.key),
                    license::device_label()
                ))
            ));
        }
        Action::Deactivate => {
            if license.activation().is_none() {
                say(&format!(
                    "  {}\n",
                    c::dim("No key is activated on this device.")
                ));
                return Ok(());
            }
            term::try_task("Freeing this device", license.deactivate(), |()| {
                "Freed this device".into()
            })
            .await
            .map_err(|e| {
                NitError::new(
                    "Couldn't deactivate the key",
                    Some(e),
                    Some("Check your connection and try again.".into()),
                )
            })?;
            say(&format!(
                "\n  {} This device no longer uses your key {}\n",
                c::green("✓"),
                c::dim("· it can be activated on another")
            ));
        }
    }
    Ok(())
}
