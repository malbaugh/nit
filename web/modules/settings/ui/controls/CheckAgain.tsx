import { useState } from "react";
import { isUnreachable, reasonOf } from "~/shared/server/answers";
import { IconButton } from "~/ui/Button";
import { Refresh } from "~/ui/icons";
import { useWork } from "~/ui/use-work";
import { Card, Row } from "./layout";

/**
 * The arrow that asks again. A check that returns a promise is shown under way, then says beside
 * the arrow that it checked, for a moment, or why it couldn't, until the next press. The arrow
 * makes one turn per click: most checks answer too fast to show a wait.
 */
export function CheckAgain({ onCheck }: { onCheck: () => unknown }) {
  const [turns, setTurns] = useState(0);
  const { isSlow, isDone, error, isBusy, start } = useWork({ isDoneBrief: true });
  const check = () => {
    if (isBusy()) return;
    setTurns((n) => n + 1);
    const asked = onCheck();
    if (asked instanceof Promise) start(() => asked);
  };
  const why = !error ? null : isUnreachable(error) ? "nit isn't answering." : reasonOf(error) || "Couldn't check.";
  return (
    <>
      {why || isDone ? (
        <span
          role={why ? "alert" : "status"}
          title={why || undefined}
          className={`min-w-0 max-w-56 truncate text-caption ${why ? "text-red" : "text-ink-3"}`}
        >
          {why || "Checked just now"}
        </span>
      ) : null}
      <IconButton label="Check again" side="top" className="-mr-1.5" loading={isSlow} onClick={check}>
        <Refresh
          width={14}
          height={14}
          className="transition-transform duration-240 ease-out"
          style={{ transform: `rotate(${turns * 360}deg)` }}
        />
      </IconButton>
    </>
  );
}

/** A state as an indicator: a dot and a few words, with a way to ask again. */
export function Status({ tone, text, onCheck }: { tone: string; text: string; onCheck?: () => unknown }) {
  return (
    <span className="flex min-w-0 items-center gap-2 text-body text-ink-2">
      <span aria-hidden className={`size-1.5 shrink-0 rounded-full ${tone}`} />
      <span className="truncate">{text}</span>
      {onCheck ? <CheckAgain onCheck={onCheck} /> : null}
    </span>
  );
}

/** A page whose answer couldn't be read: one row that says so, with a way to ask again. */
export function Unread({ label, find, onCheck }: { label: string; find: string; onCheck: () => unknown }) {
  return (
    <Card>
      <Row label={label} find={find}>
        <Status tone="bg-red" text="Couldn't be read" onCheck={onCheck} />
      </Row>
    </Card>
  );
}
