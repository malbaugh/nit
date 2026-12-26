// The page's structure rules:
//   - layers: shared -> modules -> app; no import goes up. In a module, the logic is below its ui/.
//     web/ui imports only itself and shared/lib. shared/ may name a module's type, never run its code;
//   - components: a module's are in its ui/;
//   - names: a file is named in kebab-case (review-service.ts), a component's as the component is (Peek.tsx);
//   - imports: ~/ (web/) for another folder or module, ./ and ../ inside one;
//   - no barrels: no index file, and nothing passed on from another file. ui/icons.ts is the one list
//     of the icons nit draws, each from its own file of the package;
//   - time: a timer function is called only in web/shared/lib/async.ts;
//   - dates: read, said and compared by web/shared/lib/date.ts (@internationalized/date); Date.now()
//     is only a clock;
//   - queries: asked for with queryClient.query(), not the methods it replaces;
//   - listeners: none attached when a file is imported (top level);
//   - state: no module-level `let`.
//   bun scripts/layers.ts --check   fail on any file that breaks one, and say which
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, relative, resolve } from "node:path";

const web = join(import.meta.dir, "..", "web");

/** How high a file is: it imports what is as high as it is, or lower. */
function rankOf(name: string): { layer: string; rank: number } | null {
  const [top, part, inner] = name.split("/");
  if (top === "app" || name === "main.tsx") return { layer: "app", rank: 4 };
  if (top === "modules") {
    return inner === "ui" ? { layer: `modules/${part}/ui`, rank: 3 } : { layer: `modules/${part}`, rank: 2 };
  }
  if (top === "shared") return part === "lib" ? { layer: "shared/lib", rank: 0 } : { layer: "shared", rank: 1 };
  return top === "ui" ? { layer: "ui", rank: 1 } : null;
}
const TIMER = /\b(setTimeout|setInterval|requestAnimationFrame|requestIdleCallback)\b/;
const OLD_QUERY = /\b(ensure|fetch|prefetch)(Infinite)?Query(Data)?\(/;
const TIME_FILE = "shared/lib/async.ts";
const DATE = /\bnew Date\b|\bDate\.(parse|UTC)\b|\bIntl\.DateTimeFormat\b|\.toLocale(Date|Time)String\b/;
const DATE_FILE = "shared/lib/date.ts";

function sources(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return sources(path);
    return /\.tsx?$/.test(name) && !/\.test\.tsx?$/.test(name) && !name.endsWith(".d.ts") ? [path] : [];
  });
}

/** The commands' list, which the docs and the server read too: its icons are all that is drawn in it. */
const NOT_A_COMPONENT = "modules/commands/actions.tsx";

/** review-service, or Peek for a component and its test. */
const KEBAB = /^[a-z0-9]+(-[a-z0-9]+)*$/;
const COMPONENT = /^[A-Z][A-Za-z0-9]*$/;

/** The files, tests too, that are named another way. */
function misnamed(dir: string): string[] {
  return readdirSync(dir).flatMap((name) => {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) return name === "dist" ? [] : misnamed(path);
    if (!/\.tsx?$/.test(name)) return [];
    const stem = name.replace(/(\.test|\.d)?\.tsx?$/, "");
    const isFine = KEBAB.test(stem) || (COMPONENT.test(stem) && (name.endsWith(".tsx") || name.endsWith(".test.ts")));
    return isFine ? [] : [`web/${relative(web, path)}: kebab-case, or PascalCase for a component`];
  });
}

/** What a file belongs to: its module, or its folder in web/. */
const homeOf = (name: string) => name.split("/").slice(0, name.startsWith("modules/") ? 2 : 1).join("/");
const isNested = (name: string) => name.includes("/");

/** Each rule this file breaks, with the line it breaks it on. */
function violations(file: string): string[] {
  const name = relative(web, file);
  const from = rankOf(name);
  const found: string[] = [];
  if (from?.rank === 2 && name.endsWith(".tsx") && name !== NOT_A_COMPONENT) {
    found.push(`web/${name}: a module's components go in its ui/`);
  }
  if (/(^|\/)index\.tsx?$/.test(name)) found.push(`web/${name}: an index file: import from the file itself`);
  readFileSync(file, "utf8")
    .split("\n")
    .forEach((line, index) => {
      const at = `web/${name}:${index + 1}`;
      const code = line.replace(/\/\/.*$/, "");
      if (/^\s*(\*|\/\*)/.test(line)) return;
      if (name !== TIME_FILE && TIMER.test(code)) found.push(`${at}: a timer outside shared/lib/async.ts`);
      if (name !== DATE_FILE && DATE.test(code)) found.push(`${at}: a date handled outside shared/lib/date.ts`);
      if (/^\S.*\baddEventListener\b/.test(code)) found.push(`${at}: a listener attached when the file is imported`);
      if (/^export\b.*\bfrom\s+["'][.~]/.test(code)) found.push(`${at}: passed on from another file: import it from there`);
      if (OLD_QUERY.test(code)) found.push(`${at}: deprecated by TanStack Query: queryClient.query()`);
      if (/^let\s/.test(code)) found.push(`${at}: a module-level let`);
      const quoted = /\bfrom\s+["']([.~]\/?[^"']*)["']|\bimport\s*\(\s*["']([.~]\/?[^"']*)["']/.exec(code);
      const target = quoted?.[1] ?? quoted?.[2];
      if (!target) return;
      const path = target.startsWith("~/") ? target.slice(2) : relative(web, resolve(dirname(file), target));
      if (isNested(name) && target.startsWith(".") !== (homeOf(path) === homeOf(name))) {
        found.push(`${at}: ${target}: ~/ for another folder or module, ./ and ../ inside one`);
      }
      const to = rankOf(path);
      if (!to || !from) return;
      const isOnlyType = from.layer === "shared" && /^\s*import type\b/.test(code);
      const isUp = to.rank > from.rank && !isOnlyType;
      const isUiReach = from.layer === "ui" && to.layer === "shared";
      if (isUp || isUiReach) found.push(`${at}: ${from.layer} imports ${to.layer}, a layer above it`);
    });
  return found;
}

const broken = [...misnamed(web), ...sources(web).flatMap(violations)];
if (broken.length) {
  console.error(`The page's structure rules are broken (scripts/layers.ts says why):\n  ${broken.join("\n  ")}`);
  process.exit(1);
}
