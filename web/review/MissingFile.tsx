import { useQuery } from "@tanstack/react-query";
import { INavigationService } from "../platform/navigationService";
import { allFilesQuery } from "../platform/query";
import { useStore } from "../platform/state";
import { useService } from "../platform/useService";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { Page } from "../ui/icons";
import { basename, dirname } from "../ui/paths";
import { namesakes } from "./namesakes";

/** A link to a file this folder doesn't have: it often only moved, so what has its name is a click away. */
export function MissingFile({ path }: { path: string }) {
  const navigation = useService(INavigationService);
  const rev = useStore((s) => s.rev);
  const all = useQuery(allFilesQuery(rev));
  const found = namesakes(path, all.data ?? []);
  return (
    <EmptyState
      icon={<Page />}
      title={`${basename(path)} isn't here`}
      body="It was moved or deleted, or this branch never had it."
      actions={
        <Button tone="secondary" onClick={() => navigation.goBack()}>
          Back to the review
        </Button>
      }
    >
      {found.length ? (
        <section aria-label="Files with its name" className="-mx-2">
          <h2 className="px-2 pb-1 text-caption text-ink-3">With its name</h2>
          <ul>
            {found.map((p) => (
              <li key={p}>
                <button
                  type="button"
                  title={p}
                  onClick={() => navigation.openLocation({ path: p, line: 1 })}
                  className="flex h-8 w-full items-center gap-2 rounded-control px-2 text-left text-body outline-none hover:bg-hover focus-visible:shadow-focus-field"
                >
                  <span className="shrink-0 text-ink">{basename(p)}</span>
                  <span className="min-w-0 truncate text-caption text-ink-3">{dirname(p).replace(/\/$/, "")}</span>
                </button>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </EmptyState>
  );
}
