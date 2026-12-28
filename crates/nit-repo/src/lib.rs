//! The repository and its forge: git, snapshots, PR checkouts, file categories, merges, GitHub,
//! and the commands a repository or you can set in config (`config.rs`).

pub mod assemble;
pub mod categories;
pub mod checkout;
pub mod config;
pub mod copies;
mod fetch;
pub mod git;
pub mod github;
mod history;
pub mod kept;
mod listing;
pub mod lockfile;
pub mod merge;
pub mod packages;
#[cfg(any(test, feature = "testing"))]
pub mod page;
mod patch;
pub mod people;
pub mod poll;
pub mod project;
pub mod proposals;
pub mod resolve;
pub mod review_patch;
pub mod snapshot;
pub mod watched;

/// Drops the big result caches kept in memory (lists, merges, file texts), for memory pressure.
pub fn clear_caches() {
    assemble::clear_cache();
    resolve::clear_cache();
    git::clear_cache();
    merge::clear_cache();
    proposals::clear_cache();
}
