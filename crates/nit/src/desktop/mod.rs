//! nit as an application of your desktop: nit's Mac app (`mac.rs`), or its desktop entry on
//! Linux (`linux.rs`). Each opens nit's links (`nit://…`). Which one stands behind these names is
//! chosen here, once; each is written its own way, as a signed bundle and a text file fail
//! differently.

#[cfg(not(target_os = "macos"))]
use linux as here;
#[cfg(target_os = "macos")]
use mac as here;

// Linux's entry is pure text, tested on every machine.
pub mod linux;
#[cfg(target_os = "macos")]
pub mod mac;
#[cfg(target_os = "macos")]
pub mod services;

/// What `nit uninstall` says it takes away.
pub use here::WHAT;

/// Whether nit's app or desktop entry is there.
#[must_use]
pub fn installed() -> bool {
    here::installed()
}

/// Takes nit's app or desktop entry away: `nit uninstall`.
pub fn remove() {
    here::remove();
}

/// The scheme nit's links open at (`nit://start`), where something opens them. A page starts nit
/// with it once nit has stopped.
#[must_use]
pub fn scheme_if_installed() -> Option<&'static str> {
    installed().then(crate::this_nit::scheme)
}
