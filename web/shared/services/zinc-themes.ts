import type { ColorScheme } from "@pierre/theming";
import type { EditorThemeFile } from "./editor-themes";

/**
 * Zinc Dark and Zinc Light, nit's own pair, in the colours of Tailwind CSS's palette. Their surfaces
 * are a plain grey, so the only green and red behind code are the diff's. The code's colours leave
 * both out for the same reason, and plain names stay the text's colour.
 */
type Palette = {
  page: string;
  side: string;
  text: string;
  /** Names a step quieter than the text: properties and parameters. */
  name: string;
  punctuation: string;
  comment: string;
  keyword: string;
  function: string;
  type: string;
  string: string;
  number: string;
  accent: string;
};

const PALETTES: Record<ColorScheme, Palette> = {
  dark: {
    page: "#18181b", // zinc-900
    side: "#09090b", // zinc-950
    text: "#f4f4f5", // zinc-100
    name: "#d4d4d8", // zinc-300
    punctuation: "#9f9fa9", // zinc-400
    comment: "#94949f", // between zinc-400 and zinc-500, which is too dim on a changed word
    keyword: "#c4b4ff", // violet-300
    function: "#74d4ff", // sky-300
    type: "#46ecd5", // teal-300
    string: "#fee685", // amber-200
    number: "#ffb86a", // orange-300
    accent: "#00bcff", // sky-400
  },
  light: {
    page: "#ffffff",
    side: "#f4f4f5", // zinc-100
    text: "#18181b", // zinc-900
    name: "#3f3f46", // zinc-700
    punctuation: "#52525c", // zinc-600
    comment: "#666670", // between zinc-500 and zinc-600
    keyword: "#7008e7", // violet-700
    function: "#0069a8", // sky-700
    type: "#00786f", // teal-700
    string: "#973c00", // amber-800
    number: "#ca3500", // orange-700
    accent: "#0069a8", // sky-700
  },
};

/** As an editor writes a theme, so the code and the app read it the way they read any other. */
function zinc(
  type: ColorScheme,
  p: Palette,
): EditorThemeFile & { name: string; displayName: string; type: ColorScheme } {
  const rule = (scope: string, foreground: string) => ({ scope, settings: { foreground } });
  return {
    name: `zinc-${type}`,
    displayName: type === "dark" ? "Zinc Dark" : "Zinc Light",
    type,
    colors: {
      "editor.background": p.page,
      "editor.foreground": p.text,
      "sideBar.background": p.side,
      "sideBar.foreground": p.text,
      focusBorder: p.accent,
      "textLink.foreground": p.accent,
      "symbolIcon.functionForeground": p.function,
      "symbolIcon.interfaceForeground": p.type,
      "symbolIcon.classForeground": p.number,
      "symbolIcon.variableForeground": p.keyword,
    },
    tokenColors: [
      rule("variable, meta.embedded, source", p.text),
      rule("variable.other.property, support.type.property-name, meta.object-literal.key", p.name),
      rule("variable.parameter", p.name),
      rule("punctuation, meta.brace, keyword.operator", p.punctuation),
      rule("comment", p.comment),
      rule("keyword, storage, variable.language, meta.preprocessor", p.keyword),
      rule(
        "entity.name.function, support.function, meta.function-call, markup.heading, entity.name.section",
        p.function,
      ),
      rule("entity.name.tag, entity.name.label, markup.link, string.other.link", p.function),
      rule("entity.name.type, entity.name.namespace, support.type, support.class", p.type),
      rule("entity.other.attribute-name", p.type),
      rule("string, markup.inline.raw", p.string),
      rule("constant, string.regexp", p.number),
    ],
  };
}

export const ZINC_THEMES = [zinc("dark", PALETTES.dark), zinc("light", PALETTES.light)];
