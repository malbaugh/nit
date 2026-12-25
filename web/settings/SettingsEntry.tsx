import { lazyRouteComponent } from "@tanstack/react-router";
import { Suspense, useState } from "react";
import { setState, useStore } from "../platform/state";
import { IconButton } from "../ui/IconButton";
import { Settings as SettingsIcon } from "../ui/icons";

/** Settings' code, fetched the first time it opens: a review that never opens it never loads it. */
const Dialog = lazyRouteComponent(() => import("./Settings"), "SettingsDialog");

/** That code now, for a review whose address opens at Settings: it is then drawn at once, with no step between. */
export const loadSettings = () => Dialog.preload?.();

/** The gear in the sidebar footer; ⌘, works from anywhere. */
export function SettingsButton() {
  return (
    <IconButton label="Settings" keys="Mod+," side="top" onClick={() => setState({ settingsOpen: true })}>
      <SettingsIcon />
    </IconButton>
  );
}

/** Settings over a review, loaded as it first opens and kept from then on. */
export function SettingsDialog() {
  const open = useStore((s) => s.settingsOpen);
  const [wanted, setWanted] = useState(open);
  if (open && !wanted) setWanted(true);
  return wanted ? (
    <Suspense fallback={null}>
      <Dialog />
    </Suspense>
  ) : null;
}
