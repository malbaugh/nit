import { expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { Glob } from "bun";

// The scales in tokens.css are the only values the page uses. Each of these is a way a one-off
// gets back in; the message says what to write instead.
const BANNED: [pattern: RegExp, instead: string][] = [
  [/text-\[[\d.]+px\]/, "a font size outside the type scale: text-micro, caption, body, reading, title, display"],
  [/rounded-\[[\d.]+px\]/, "a radius outside rounded-chip, control, card, window"],
  [
    /shadow-\[[^\]]*var\(--line/,
    "a hand-typed hairline: shadow-hairline-t/b/l/r/y, or ring / inset-ring with ring-line",
  ],
  [/-\[\d*\.5px\]/, "half a pixel: text and edges land on whole pixels"],
  [/\[@media\(hover:hover\)\]:/, "Tailwind's hover: already applies only where a pointer can hover"],
  [
    /transition-\[(?:background-color|color|opacity|transform|box-shadow|filter|scale)[,\]]/,
    "a typed-out transition list: transition, or transition-colors",
  ],
  [
    /transition-transform\b[^"`]*hover:|hover:[^"`]*transition-transform\b/,
    "a highlight that can't fade, as only its movement does: transition",
  ],
  [
    /cubic-bezier|\bease-in\b(?!-)/,
    "a one-off curve: ease-out arrives and leaves, ease-in-out turns or slides in place",
  ],
  [
    /transition-\[[^\]]*(?:width|height|margin|padding|top|left|right|bottom)/,
    "a move the page lays out again each frame: a transform",
  ],
  [
    /(?<![\w-])overflow-(?:[xy]-)?auto(?!\s+(?:@[\w/-]+:)?overscroll-)/,
    "a list macOS pulls past its ends: scrolls, or overscroll-none / -y-none / -x-none after it",
  ],
  [/\? "rotate-90"/, "an arrow of its own: ui/Disclosure turns them all alike"],
  [/bg-\[oklch\(0_0_0/, "a dimmed page of its own: veil, which keeps its dialog's time"],
  [/\b(?:bg-hover-2|shadow-(?:btn|card|overlay)|ease-out-strong)\b/, "a token that was renamed: see tokens.css"],
  [/\btext-white\b|\bbrightness-\d+/, "text-on-accent on a filled accent, and a hover colour instead of a filter"],
  [/(?:width|height)=\{1[01357]\}/, "an icon size outside 12, 14 and 16"],
  [
    /\bfixed\b[^"`]*-translate-x-1\/2/,
    "an overlay centred with a transform: inset-x-0 mx-auto keeps its text on whole pixels",
  ],
];

test("no one-off values outside the token file", () => {
  const web = join(import.meta.dir, "..");
  const found: string[] = [];
  for (const file of new Glob("**/*.{ts,tsx}").scanSync(web)) {
    if (file.includes(".test.")) continue;
    readFileSync(join(web, file), "utf8")
      .split("\n")
      .forEach((line, i) => {
        for (const [pattern, instead] of BANNED) if (pattern.test(line)) found.push(`${file}:${i + 1}: ${instead}`);
      });
  }
  expect(found).toEqual([]);
});
