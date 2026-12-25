import type { Pane } from "../../conversation/sheets";
import { ChatLines, CodeBracketsSquare, FolderOpen, GitCompare, Search, Sparks } from "../../ui/icons";

/** What the left pane lists. */
export type FilesView = "changed" | "all" | "search";

export const FILE_VIEWS: { value: FilesView; label: string; icon: React.ReactNode; keys?: string }[] = [
  { value: "changed", label: "Changed files", icon: <GitCompare /> },
  { value: "all", label: "All files", icon: <FolderOpen /> },
  { value: "search", label: "Search", icon: <Search />, keys: "Mod+Shift+f" },
];

export const SIDE_VIEWS: { value: Pane; label: string; icon: React.ReactNode }[] = [
  { value: "outline", label: "Outline", icon: <CodeBracketsSquare /> },
  { value: "comments", label: "Comments", icon: <ChatLines /> },
  { value: "ai", label: "AI", icon: <Sparks /> },
];
