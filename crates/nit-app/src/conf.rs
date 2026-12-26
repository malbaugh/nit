//! Every setting is one key in `~/.config/nit/config.toml`, and `Config` is the only place one is
//! defined: reading and writing the file, the checks, the JSON schema editors complete from, and
//! the page's settings list all come from it. Secrets stay in the keychain; state that isn't a
//! setting (viewed files, drafts, panel widths) stays in nit's database.

pub mod file;
pub mod languages;
pub mod migrate;
pub mod page;
pub mod schema;
pub mod settings;

#[cfg(test)]
mod tests;
