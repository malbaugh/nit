import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { rustVersion } from "./compile";

const root = join(import.meta.dir, "..");
const toml = <T>(file: string) => Bun.TOML.parse(readFileSync(join(root, file), "utf8")) as T;
type Mise = { tools: { rust: { version: string } } };
type Cargo = { workspace: { package: { "rust-version": string } } };

test("mise, its CI settings and the crates ask for the Rust version rust-toolchain.toml pins", () => {
  const pinned = rustVersion();
  expect(toml<Mise>("mise.toml").tools.rust.version).toBe(pinned);
  expect(toml<Mise>("mise.ci.toml").tools.rust.version).toBe(pinned);
  // Cargo's rust-version is the oldest compiler the crates build with, named without its patch.
  const [major, minor] = pinned.split(".");
  expect(toml<Cargo>("crates/Cargo.toml").workspace.package["rust-version"]).toBe(`${major}.${minor}`);
});
