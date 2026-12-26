//! The repository and its forge: git, snapshots, PR checkouts, file categories, merges, GitHub,
//! and the commands a repository or you can set in config (`config.rs`).

pub mod categories;
pub mod checkout;
pub mod config;
pub mod copies;
mod fetch;
pub mod git;
pub mod github;
mod history;
pub mod kept;
pub mod lockfile;
pub mod merge;
pub mod packages;
mod patch;
pub mod people;
pub mod poll;
pub mod project;
pub mod resolve;
pub mod review_patch;
pub mod snapshot;
pub mod watched;
