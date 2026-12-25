import { baseName, otherThanPullRequest, UNCOMMITTED } from "../../platform/bases";
import { lastSeen } from "../../platform/lastSeen";
import { setState, useStore } from "../../platform/state";
import { Tooltip } from "../../ui/Tooltip";

/**
 * What the review is compared with, at the head of the file list: press it for another. On a base
 * that isn't its pull request's, it says so. `alone`: the branch is its own base, named once.
 */
export function BaseButton({ alone = false }: { alone?: boolean }) {
  const base = useStore((s) => s.data?.base ?? lastSeen?.base);
  const own = useStore(otherThanPullRequest);
  if (!base) return null;
  const uncommitted = base === UNCOMMITTED;
  const name = uncommitted ? "uncommitted" : baseName(base);
  const label = own
    ? `Compared with ${name}, not the pull request's ${baseName(own)}. Change base`
    : uncommitted
      ? "What isn't committed yet. Change base"
      : `Compared with ${base}. Change base`;
  return (
    <>
      {uncommitted || alone ? null : <span className="shrink-0 text-caption text-ink-3">into</span>}
      <Tooltip label={label} keys="g b">
        <button
          type="button"
          aria-label={label}
          aria-haspopup="dialog"
          onClick={() => setState({ palette: "bases" })}
          className={`-mx-1 flex h-5 min-w-0 items-center rounded-chip px-1 hover:bg-hover hover:text-ink active:scale-97 ${
            own ? "text-orange-ink" : alone ? "text-ink" : "text-ink-2"
          } ${alone ? "text-body font-medium" : "text-caption"}`}
        >
          <span
            className={`truncate underline decoration-line-strong decoration-dotted underline-offset-3 ${uncommitted || alone ? "" : "font-mono"}`}
          >
            {name}
          </span>
        </button>
      </Tooltip>
    </>
  );
}
