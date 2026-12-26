// Written by `cargo test -p nit-repo lockfiles_ts` from crates/nit-repo/src/lockfile.rs: change the Rust, never this file.

/** The lockfiles nit reads the packages of, by file name. */
export const LOCKFILES: readonly string[] = [
  "pnpm-lock.yaml",
  "yarn.lock",
  "bun.lock",
  "package-lock.json",
  "npm-shrinkwrap.json",
  "Cargo.lock",
  "go.sum",
];
