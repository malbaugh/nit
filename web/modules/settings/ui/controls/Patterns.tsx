import { Popover } from "@base-ui/react/popover";
import { useState } from "react";
import { IReviewService } from "~/modules/review/review-service";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import { useService } from "~/shared/state/service";
import { POPUP } from "~/ui/Menu";
import { useWork } from "~/ui/use-work";
import { refreshConfig, useEntry } from "./Setting";

/**
 * Your own patterns for what counts as this kind of file (`files.*` in config.toml): a small
 * mark by the switch with how many there are, opening a field with one pattern a line. Saved
 * once, when the field closes. Patterns nit refuses keep the field open with the reason under
 * them; Esc then drops the change.
 */
export function Patterns({ label, configKey }: { label: string; configKey: string }) {
  const review = useService(IReviewService);
  const entry = useEntry(configKey);
  const saved = Array.isArray(entry?.value) ? (entry.value as string[]) : [];
  const [open, setOpen] = useState(false);
  const [text, setText] = useState<string | null>(null);
  // While the patterns are on their way the field holds still: what is typed then would be dropped.
  const { isWorking: saving, error: refused, start, clear } = useWork();
  const error = refused ? reasonOf(refused) || "nit didn't take these patterns." : null;
  if (!entry) return null;
  const drop = () => {
    setText(null);
    clear();
    setOpen(false);
  };
  const save = () => {
    if (text === null) return setOpen(false);
    const lines = text
      .split("\n")
      .map((l) => l.trim())
      .filter(Boolean);
    if (lines.join("\n") === saved.join("\n")) return drop();
    start(async () => {
      await api.setConfig(configKey, lines.length ? lines : null);
      setText(null);
      setOpen(false);
      refreshConfig();
      void review.loadReview(); // the list sets aside other files now
    });
  };
  return (
    <Popover.Root
      open={open}
      onOpenChange={(next, details) => {
        if (next) return setOpen(true);
        if (error && details.reason === "escape-key") return drop();
        save();
      }}
    >
      <Popover.Trigger
        aria-label={`Your patterns for ${label.toLowerCase()}: ${saved.length}`}
        className={`mr-1 flex h-6 min-w-6 shrink-0 items-center justify-center gap-1 rounded-chip px-1.5 font-mono text-caption tabular-nums data-popup-open:bg-selected data-popup-open:text-ink hover:bg-hover hover:text-ink ${
          saved.length ? "text-ink-2" : "text-ink-3"
        }`}
      >
        <span aria-hidden>*</span>
        {saved.length ? <span aria-hidden>{saved.length}</span> : null}
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Positioner side="bottom" align="end" sideOffset={6} collisionPadding={12} className="z-[60]">
          <Popover.Popup className={`${POPUP} w-[280px] p-2`}>
            <textarea
              aria-label={`Patterns for ${label.toLowerCase()}, one a line`}
              rows={4}
              spellCheck={false}
              readOnly={saving}
              aria-busy={saving || undefined}
              value={text ?? saved.join("\n")}
              placeholder={"dist/**\n*.pb.go"}
              onChange={(e) => setText(e.target.value)}
              className={`block w-full resize-none rounded-control bg-inset px-2 py-1.5 font-mono text-caption text-ink inset-ring inset-ring-line placeholder:text-ink-3`}
            />
            <p
              className={`px-1 pt-1.5 text-caption leading-4 ${error ? "text-red" : "text-ink-3"}`}
              role={error ? "alert" : undefined}
            >
              {saving
                ? "Saving…"
                : error
                  ? `${error.replace(/\.?$/, ".")} Esc drops the change.`
                  : "One a line, as in .gitignore"}
            </p>
          </Popover.Popup>
        </Popover.Positioner>
      </Popover.Portal>
    </Popover.Root>
  );
}
