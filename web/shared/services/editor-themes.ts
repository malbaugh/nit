import type { ThemeLike } from "@pierre/theming";
import { api } from "../server/api";

type Rule = { scope?: string | string[]; settings?: { foreground?: string } };
export type EditorThemeFile = ThemeLike & { colors?: Record<string, string>; tokenColors?: Rule[] };

/** Asked for once: the page's colours and the highlighter both take it. */
const asked = new Map<string, Promise<EditorThemeFile>>();
export function editorTheme(name: string): Promise<EditorThemeFile> {
  const theme = asked.get(name) ?? api.editorTheme(name);
  asked.set(name, theme);
  theme.catch(() => asked.delete(name));
  return theme;
}

/**
 * What the highlighter calls each part of code, and the editor's scopes that mean the same: the
 * first of them the theme has a rule for gives its colour.
 */
const SCOPES: Record<string, string> = {
  attribute: "entity.other.attribute-name",
  boolean: "constant.language.boolean constant.language constant",
  comment: "comment",
  "comment.doc": "comment.block.documentation comment",
  constant: "variable.other.constant constant.other constant",
  "constant.builtin": "constant.language constant",
  constructor: "entity.name.type.class support.class entity.name.type",
  "diff.minus": "markup.deleted",
  "diff.plus": "markup.inserted",
  embedded: "meta.embedded source",
  emphasis: "markup.italic",
  "emphasis.strong": "markup.bold",
  enum: "entity.name.type.enum entity.name.type support.type",
  function: "entity.name.function support.function",
  "function.builtin": "support.function entity.name.function",
  "function.method": "entity.name.function.member entity.name.function meta.function-call",
  keyword: "keyword.control keyword storage.type storage",
  "keyword.operator": "keyword.operator keyword",
  label: "entity.name.label entity.name",
  link_text: "string.other.link markup.link",
  link_uri: "markup.underline.link markup.link",
  namespace: "entity.name.namespace entity.name.type.module entity.name.type",
  number: "constant.numeric constant",
  operator: "keyword.operator punctuation",
  preproc: "meta.preprocessor keyword.control.directive keyword.control keyword",
  primary: "variable.other variable",
  property: "variable.other.property support.type.property-name meta.object-literal.key variable.other variable",
  "property.json_key": "support.type.property-name.json support.type.property-name",
  punctuation: "punctuation",
  "punctuation.bracket": "punctuation.definition.block meta.brace punctuation",
  "punctuation.delimiter": "punctuation.separator punctuation",
  "punctuation.list_marker": "punctuation.definition.list.begin.markdown punctuation",
  "punctuation.special": "punctuation.definition.template-expression punctuation.section.embedded punctuation",
  selector: "entity.other.attribute-name.class.css entity.name.tag.css entity.name.tag",
  "selector.class": "entity.other.attribute-name.class.css entity.other.attribute-name.class",
  "selector.id": "entity.other.attribute-name.id.css entity.other.attribute-name.id",
  "selector.pseudo": "entity.other.attribute-name.pseudo-class.css entity.other.attribute-name.pseudo-class",
  string: "string.quoted string",
  "string.escape": "constant.character.escape constant.character string",
  "string.regex": "string.regexp string",
  "string.special": "string.other string",
  "string.special.symbol": "constant.other.symbol string",
  tag: "entity.name.tag",
  "text.literal": "markup.inline.raw markup.raw string",
  title: "markup.heading entity.name.section",
  type: "entity.name.type support.type support.class storage.type",
  "type.builtin": "support.type.primitive support.type.builtin support.type entity.name.type",
  "type.interface": "entity.name.type.interface entity.name.type",
  variable: "variable.other.readwrite variable.other variable",
  "variable.parameter": "variable.parameter variable",
  "variable.special": "variable.language variable",
  variant: "variable.other.enummember constant.other entity.name.type",
};

/** Every scope the theme colours, with its colour. A later rule stands over an earlier one, as in the editor. */
function rulesOf({ tokenColors = [] }: EditorThemeFile) {
  const rules = new Map<string, string>();
  for (const { scope, settings } of tokenColors) {
    if (!settings?.foreground) continue;
    // Only on its own: "comment" is any comment, "source.css comment" some.
    for (const one of [scope ?? []].flat().flatMap((s) => s.split(",")))
      if (one.trim() && !/\s/.test(one.trim())) rules.set(one.trim(), settings.foreground);
  }
  return rules;
}

/** The colour of the rule that says the most about a scope: `string.quoted`'s before `string`'s. */
function colorOf(rules: Map<string, string>, scope: string) {
  for (let of = scope; of; of = of.slice(0, Math.max(0, of.lastIndexOf(".")))) {
    const color = rules.get(of);
    if (color) return color;
  }
  return undefined;
}

/** An editor's theme as the highlighter takes one: a colour for each part of code. */
export function toHighlighterTheme(theme: EditorThemeFile) {
  const rules = rulesOf(theme);
  const colors = theme.colors ?? {};
  const syntax: Record<string, { color: string }> = {};
  for (const [part, scopes] of Object.entries(SCOPES)) {
    const color = scopes
      .split(" ")
      .map((scope) => colorOf(rules, scope))
      .find(Boolean);
    if (color) syntax[part] = { color };
  }
  return {
    name: theme.name,
    appearance: theme.type === "light" ? ("light" as const) : ("dark" as const),
    style: { ...colors, text: colors["editor.foreground"], background: colors["editor.background"], syntax },
  };
}
