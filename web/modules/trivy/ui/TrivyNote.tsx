import { useState } from "react";
import { MessageLine, MessageSlot } from "~/modules/comments/ui/Message";
import { useStore } from "~/shared/state/state";
import { OpenNewWindow, ShieldWarning } from "~/ui/icons";
import { LEVEL_INK, LEVEL_WORDS, notesOf } from "../trivy-service";

/** What Trivy found on these lines, under them: the worst first, all of it on a click. */
export function TrivyNote({ path, end }: { path: string; end: number }) {
  const [open, setOpen] = useState(false);
  const here = useStore((s) => (s.trivy?.state === "done" ? notesOf(s.trivy.findings, path).get(end) : undefined));
  if (!here?.length) return null;
  const [worst] = here;
  return (
    <MessageSlot>
      <MessageLine
        mark={<ShieldWarning className={LEVEL_INK[worst.severity]} />}
        label="Trivy"
        text={
          here.length === 1
            ? `${LEVEL_WORDS[worst.severity]} · ${worst.title}`
            : `${here.length} findings · ${worst.title}`
        }
        open={open}
        onToggle={() => setOpen((o) => !o)}
      >
        <ul className="flex flex-col gap-1.5">
          {here.map((f) => (
            <li key={f.rule} className="flex min-w-0 items-baseline gap-2">
              <span className={`w-14 shrink-0 text-caption font-medium ${LEVEL_INK[f.severity]}`}>
                {LEVEL_WORDS[f.severity]}
              </span>
              <span className="min-w-0 flex-1">
                <span className="text-ink">{f.title}</span> <span className="text-caption text-ink-3">{f.rule}</span>
              </span>
              {f.url ? (
                <a
                  href={f.url}
                  target="_blank"
                  rel="noreferrer"
                  className="flex shrink-0 items-center gap-1 text-caption text-ink-3 hover:text-ink"
                >
                  Read more
                  <OpenNewWindow width={12} height={12} />
                </a>
              ) : null}
            </li>
          ))}
        </ul>
      </MessageLine>
    </MessageSlot>
  );
}
