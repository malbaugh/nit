import { createFileTreeIconResolver, getBuiltInSpriteSheet } from "@pierre/trees";

/** The file list's own icons, for a file named anywhere else: the same picture in the same colour. */
const { resolveIcon } = createFileTreeIconResolver({ set: "complete", colored: true });
const PICTURES = new Map(
  [...getBuiltInSpriteSheet("complete").matchAll(/<symbol id="([^"]+)" viewBox="([^"]+)">([\s\S]*?)<\/symbol>/g)].map(
    ([, name, viewBox, drawing]) => [name, { viewBox, drawing }],
  ),
);

/** Which colour (`styles/overview.css`) a kind of file is drawn in; grey for the rest. */
const HUES: Record<string, string[]> = {
  blue: ["biome", "c", "cpp", "docker", "python", "typescript", "vscode", "webpack"],
  cyan: ["go", "oxc", "react", "tailwind"],
  green: ["bash", "markdown", "svgo", "vue"],
  indigo: ["bootstrap", "css", "eslint", "terraform", "wasm"],
  orange: ["claude", "git", "html", "json", "rust", "svg", "swift", "zig", "zip"],
  pink: ["graphql", "image", "sass"],
  purple: ["astro", "database", "vite"],
  red: ["npm", "postcss", "ruby", "svelte", "yml"],
  teal: ["mcp", "prettier", "table"],
  yellow: ["babel", "browserslist", "javascript"],
};
const HUE = new Map(Object.entries(HUES).flatMap(([hue, kinds]) => kinds.map((kind) => [kind, hue])));

export function FileIcon({ path }: { path: string }) {
  const icon = resolveIcon("file-tree-icon-file", path);
  const picture = PICTURES.get(icon.name);
  if (!picture) return null;
  return (
    <svg
      aria-hidden="true"
      width={16}
      height={16}
      viewBox={picture.viewBox}
      data-file-hue={HUE.get(icon.token ?? "")}
      className="shrink-0 text-ink-3"
      // biome-ignore lint/security/noDangerouslySetInnerHtml: a drawing from the icon library, picked by name
      dangerouslySetInnerHTML={{ __html: picture.drawing }}
    />
  );
}
