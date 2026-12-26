import { expect, test } from "bun:test";
import { partsNamed } from "./layers";

const parts = (name: string, source: string) => partsNamed(name, source).map(({ to, line }) => `${line} ${to}`);

test("a nested use group names each of its parts", () => {
  const source = "use crate::{daemon::{a, b}, server::c};\nfn f() { crate::link::ask(); }\n";
  expect(parts("commands/open.rs", source)).toEqual(["1 daemon", "1 server", "2 link"]);
});

test("super:: is read from the file's own module", () => {
  const source = "use super::release::{asset_url, newer};\nuse super::*;\n";
  expect(parts("app/changes.rs", source)).toEqual(["1 app/release"]);
  expect(parts("daemon.rs", "use super::link::ask;\n")).toEqual(["1 link"]);
  expect(parts("daemon/socket.rs", "use super::super::server::AppState;\n")).toEqual(["1 server"]);
});

test("super:: in an inline module is its file", () => {
  const source = "mod tests {\n    use super::check;\n}\n";
  expect(parts("app/changes.rs", source)).toEqual(["2 app/changes"]);
});

test("a path in a comment or a string names nothing", () => {
  const source = '// crate::server\nlet a = "crate::daemon {";\nlet b = \'{\';\nuse crate::link::{self, ask};\n';
  expect(parts("commands/open.rs", source)).toEqual(["4 link"]);
});
