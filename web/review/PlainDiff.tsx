import type { FileDiffMetadata } from "@pierre/diffs";
import { FileDiff } from "@pierre/diffs/react";
import { useTheme } from "../platform/themeService";
import { HIGHLIGHTER } from "./Code";
import { DIFF_CSS } from "./code-view";

/** A change in one column, in the review's own colours, with nothing around it: one shown inside something else. */
export function PlainDiff({ diff }: { diff: FileDiffMetadata }) {
  const { darkThemeName, lightThemeName, resolvedColorScheme } = useTheme();
  const options = {
    theme: { dark: darkThemeName, light: lightThemeName },
    themeType: resolvedColorScheme,
    diffStyle: "unified" as const,
    preferredHighlighter: HIGHLIGHTER,
    diffIndicators: "bars" as const,
    lineDiffType: "word-alt" as const,
    hunkSeparators: "line-info-basic" as const,
    disableFileHeader: true,
    unsafeCSS: DIFF_CSS,
  };
  return <FileDiff fileDiff={diff} options={options} />;
}
