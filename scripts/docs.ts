// nit's docs, for the website: each page in web/modules/docs/pages/, in web/modules/docs/toc.ts's order, with its
// keys drawn as a Mac shows them and its links pointing at the site's addresses. docs/site/ builds
// nit.sidwebworks.com from what this writes, and runs it before each build; the pages themselves
// are edited here, beside the actions their keys come from.
//   bun scripts/docs.ts [folder]   write them, by default into docs/site/src/content/pages
import { existsSync, mkdirSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { defaultKeys, forSite, parsePage } from "../web/modules/docs/model";
import { TOC } from "../web/modules/docs/toc";
import { keyLabelFor } from "../web/ui/keys";

const root = join(import.meta.dir, "..");
const out = resolve(root, process.argv[2] ?? "docs/site/src/content/pages");
// Marks a file this script wrote, so it only ever removes its own.
const MARK = "<!-- Written by nit's scripts/docs.ts from web/modules/docs/pages/";

mkdirSync(out, { recursive: true });

const keys = defaultKeys(readFileSync(join(root, "web/modules/commands/actions.tsx"), "utf8"));
const mac = (key: string) => keyLabelFor(key, true);

/**
 * A line of its own, `![What it shows](/shots/name.webp)`, is a picture, drawn as the site draws it.
 * `![What it shows](/demos/name)` is an animated example: the site puts it where its mark is.
 */
function pictures(page: string, body: string) {
  return body
    .replace(/^!\[[^\]]+\]\(\/demos\/([\w-]+)\)$/gm, (_, name: string) => `<div data-example="${name}"></div>`)
    .replace(/^!\[([^\]]+)\]\((\/shots\/[\w-]+\.webp)\)$/gm, (_, alt: string, src: string) => {
      if (!existsSync(join(root, "docs/site/public", src))) throw new Error(`${page}.md shows ${src}, which isn't in docs/site/public`);
      return `<figure><img src="${src}" width="1160" height="680" alt="${alt.replaceAll('"', "&quot;")}" loading="lazy" decoding="async"></figure>`;
    });
}

const written = new Set<string>();
let order = 0;
for (const { group, pages } of TOC) {
  for (const id of pages) {
    const page = parsePage(id, group, readFileSync(join(root, "web/modules/docs/pages", `${id}.md`), "utf8"));
    // JSON strings are YAML strings too.
    const front = { title: page.title, group, order: order++, summary: forSite(page.summary, keys, mac) };
    const yaml = Object.entries(front)
      .map(([k, v]) => `${k}: ${JSON.stringify(v)}`)
      .join("\n");
    const file = `${id}.md`;
    writeFileSync(join(out, file), `---\n${yaml}\n---\n\n${MARK}${file}: edit it there. -->\n\n${pictures(id, forSite(page.body, keys, mac))}\n`);
    written.add(file);
  }
}

// A page taken out of the docs leaves the site too.
for (const file of readdirSync(out)) {
  if (!file.endsWith(".md") || written.has(file)) continue;
  if (readFileSync(join(out, file), "utf8").includes(MARK)) rmSync(join(out, file));
}
console.log(`Wrote ${written.size} pages to ${out}`);
