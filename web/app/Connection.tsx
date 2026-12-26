import { type ReactNode, useState } from "react";
import { IConnectionService } from "~/shared/services/connection-service";
import { IClipboardService } from "~/shared/services/notification-service";
import { useEvent, useService } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Button, IconButton } from "~/ui/Button";
import { Check, Copy, Plugs } from "~/ui/icons";
import { Spinner } from "~/ui/marks";

/**
 * nit's server stopped answering: a card where the toasts are says so on every screen, with the way
 * to start nit again, while the page keeps asking. It goes on its own once nit answers, so it has no
 * ×; toasts come in above it, and the full-page error that says the same hides it (overlays.css).
 */
export function Connection() {
  const unreachable = useStore((s) => s.unreachable);
  // The live region is there before its words are, or they would not be read out.
  return <output className="connection">{unreachable ? <Gone /> : null}</output>;
}

/** With nit's app here, a button starts it. Without, or when that didn't work, the command to run. */
function Gone() {
  const connection = useService(IConnectionService);
  const starting = useEvent(connection.onDidChangeStarting, () => connection.starting);
  const start = (
    <Button tone="primary" size="sm" onClick={() => connection.start()}>
      Start nit
    </Button>
  );
  if (!connection.canStart) return <Card title="nit isn't answering" about={<RunIt />} action={<CopyCommand />} />;
  if (starting === "starting")
    return <Card mark={<Spinner />} title="Starting nit" about="This goes away once it answers." />;
  // A slow start (the browser asking to open the app, a cold launch) can still be pressed again.
  if (starting === "stuck")
    return (
      <Card
        title="nit didn't start"
        about={<RunIt />}
        action={
          <>
            <CopyCommand />
            {start}
          </>
        }
      />
    );
  return <Card title="nit isn't answering" about="Still trying to reach it." action={start} />;
}

/** `mark` defaults to the unplugged icon: a JSX default parameter is one the React Compiler leaves as written. */
function Card({
  mark,
  title,
  about,
  action,
}: {
  mark?: ReactNode;
  title: string;
  about: ReactNode;
  action?: ReactNode;
}) {
  return (
    <div className="connection-card flex items-center gap-2.5 rounded-card bg-overlay py-2 pr-2.5 pl-3 text-body text-ink shadow-pop">
      <span className="flex size-4 shrink-0 items-center justify-center">
        {mark ?? <Plugs width={16} height={16} className="text-orange" />}
      </span>
      <span className="min-w-0 flex-1">
        <span className="block font-medium">{title}</span>
        <span className="block text-caption text-ink-2">{about}</span>
      </span>
      {action}
    </div>
  );
}

const RunIt = () => (
  <>
    Run <code className="font-mono text-ink">nit</code> in a terminal to start it.
  </>
);

function CopyCommand() {
  const clipboard = useService(IClipboardService);
  const [copied, setCopied] = useState(false);
  return (
    <IconButton
      label={copied ? "Copied" : "Copy the command"}
      side="top"
      onClick={async () => setCopied(await clipboard.write("nit"))}
    >
      {copied ? <Check width={16} height={16} /> : <Copy width={16} height={16} />}
    </IconButton>
  );
}
