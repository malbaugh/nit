import { useState } from "react";
import { IClipboardService } from "../platform/clipboardService";
import { useService } from "../platform/useService";
import { EmptyState } from "../ui/EmptyState";
import { Check, Copy, Plugs } from "../ui/icons";
import { Waiting } from "../ui/Working";

/** nit's server didn't answer: how to bring it back. The tab loads again by itself once it is (main.tsx). */
export function Stopped() {
  const clipboard = useService(IClipboardService);
  const [copied, setCopied] = useState(false);
  return (
    <div className="contents" data-unreachable>
      <EmptyState
        icon={<Plugs />}
        title="nit isn't running"
        body="Start it in a terminal, in any folder. Your comments are saved."
        actions={
          <button
            type="button"
            aria-label="Copy the command nit"
            onClick={async () => setCopied(await clipboard.write("nit"))}
            className="flex h-8 w-full items-center gap-2 rounded-control bg-field px-2.5 font-mono text-caption text-ink hover:bg-hover active:scale-97"
          >
            <span className="text-ink-3">$</span> nit
            <span className="ml-auto text-ink-3">
              {copied ? <Check width={14} height={14} /> : <Copy width={14} height={14} />}
            </span>
          </button>
        }
      >
        <Waiting className="text-caption text-ink-3">Waiting for nit</Waiting>
      </EmptyState>
    </div>
  );
}
