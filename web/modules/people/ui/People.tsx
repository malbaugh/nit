import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { currentFileOf } from "~/modules/review/review-service";
import { basename } from "~/shared/lib/words";
import { reasonOf } from "~/shared/server/answers";
import type { FileOwners, FilePeople } from "~/shared/server/nit";
import { filePeopleQuery, ownersQuery, suggestionsQuery } from "~/shared/server/query";
import type { Expert, SuggestedReviewer, Suggestions } from "~/shared/server/repo";
import { showPane } from "~/shared/sheets";
import { useStore } from "~/shared/state/state";
import { Button } from "~/ui/Button";
import { EmptyLine } from "~/ui/EmptyState";
import { Clock, Users } from "~/ui/icons";
import { Chip, Waiting } from "~/ui/marks";
import { Tooltip } from "~/ui/Tooltip";

/** Owners a header names before it counts the rest. */
const HEADER_OWNERS = 2;

/** "@ada, @acme/web +2": a file's owners in the room a header has. */
export function compactOwners(owners: string[]) {
  const named = owners.slice(0, HEADER_OWNERS).join(", ");
  const more = owners.length - HEADER_OWNERS;
  return more > 0 ? `${named} +${more}` : named;
}

/** What CODEOWNERS says of a file, in a line: who owns it, or why nobody does. */
export function ownersLine({ file, rule, owners }: FileOwners) {
  if (!file) return "No CODEOWNERS file.";
  if (!rule) return `No rule in ${file} matches this file.`;
  if (!owners.length) return `Unowned: ${rule} names no one.`;
  return owners.join(", ");
}

/** Why a file has nobody listed for it, and what still shows. */
export function noExperts({ folder, slow }: FilePeople["experts"]) {
  if (slow) return "git took too long to read this file's history.";
  if (folder !== null) return `New file, and no commits in ${folder || "the repository"} yet.`;
  return "git has no history for these lines.";
}

/** Why the review has nobody to suggest, and where to look instead. */
export function noSuggestions({ codeowners, slow }: Suggestions) {
  if (slow) return "git took too long to read these files' history. A file's own people still show below.";
  if (!codeowners) return "No CODEOWNERS file, and nobody else changed these files lately. A file's people show below.";
  return "Nobody but you and the change's authors owns or lately changed these files. A file's people show below.";
}

/** A person's name and, when it says something more, their GitHub login. */
const handleOf = (p: { name: string; handle: string | null }) =>
  p.handle && p.handle.toLowerCase() !== p.name.toLowerCase() ? p.handle : null;

/** Beside the code: who to ask for a review, then who knows the file you are on. nit asks no one itself. */
export function PeoplePane() {
  const rev = useStore((s) => s.rev);
  const path = useStore((s) => (s.page === "files" && !s.browse ? currentFileOf(s)?.name : undefined));
  return (
    <section aria-label="People" className="min-h-0 flex-1 scrolls px-1 pb-3">
      <Group title="Suggested reviewers">
        <Suggested rev={rev} />
      </Group>
      {path ? (
        <Group title={basename(path)}>
          <FileExperts rev={rev} path={path} />
        </Group>
      ) : (
        <Group title="This file">
          <EmptyLine>Open a changed file to see who knows it.</EmptyLine>
        </Group>
      )}
    </section>
  );
}

function Group({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="mt-3 first:mt-1">
      <h4 className="truncate px-2 pb-0.5 text-micro font-medium text-ink-3">{title}</h4>
      {children}
    </section>
  );
}

/** One person or team: their name, what marks them, and why, under it. */
function PersonRow({ name, handle, tag, why }: { name: string; handle: string | null; tag?: string; why: string }) {
  return (
    <li className="rounded-chip px-2 py-1 text-caption leading-5">
      <p className="flex min-w-0 items-center gap-1.5">
        <span className="truncate font-medium text-ink">{name}</span>
        {handle ? <span className="truncate text-ink-3">{handle}</span> : null}
        {tag ? <Chip className="ml-auto">{tag}</Chip> : null}
      </p>
      <p className="text-ink-2">{why}</p>
    </li>
  );
}

/** A read that failed, and the way to try it again. */
function Failed({ what, error, retry }: { what: string; error: unknown; retry: () => unknown }) {
  return (
    <div className="flex items-start gap-2 px-2 py-1.5">
      <p className="min-w-0 flex-1 text-caption text-ink-3">
        Couldn't read {what}: {reasonOf(error)}
      </p>
      <Button tone="secondary" size="sm" onClick={retry}>
        Try again
      </Button>
    </div>
  );
}

function Suggested({ rev }: { rev: string }) {
  const { data, error, refetch } = useQuery(suggestionsQuery(rev));
  if (error) return <Failed what="who knows these files" error={error} retry={refetch} />;
  if (!data) return <Waiting className="px-2 py-1.5 text-caption text-ink-3">Reading who changed these files</Waiting>;
  if (!data.people.length) return <EmptyLine>{noSuggestions(data)}</EmptyLine>;
  return (
    <>
      <ul aria-label="Suggested reviewers">
        {data.people.map((p: SuggestedReviewer) => (
          <PersonRow
            key={p.handle ?? p.email ?? p.name}
            name={p.name}
            handle={handleOf(p)}
            tag={p.team ? "Team" : undefined}
            why={p.why.join(" · ")}
          />
        ))}
      </ul>
      {data.codeowners ? null : <EmptyLine>No CODEOWNERS file: these come from git history.</EmptyLine>}
      {data.slow ? <EmptyLine>git took too long to read the history: owners only.</EmptyLine> : null}
    </>
  );
}

function FileExperts({ rev, path }: { rev: string; path: string }) {
  const { data, error, refetch } = useQuery(filePeopleQuery(rev, path));
  if (error) return <Failed what="who knows this file" error={error} retry={refetch} />;
  if (!data) return <Waiting className="px-2 py-1.5 text-caption text-ink-3">Reading who changed these lines</Waiting>;
  const { owners, experts } = data;
  const tagOf = (e: Expert) => (e.role === "you" ? "You" : e.role === "author" ? "Author" : undefined);
  return (
    <>
      <p className="px-2 py-1 text-caption leading-5">
        <span className="mr-1.5 font-medium text-ink">Owners</span>
        <span className={owners.owners.length ? "text-ink-2" : "text-ink-3"}>{ownersLine(owners)}</span>
        {owners.rule && owners.owners.length ? <span className="ml-1.5 text-ink-3">by {owners.rule}</span> : null}
      </p>
      {experts.people.length ? (
        <ul aria-label="Who knows this file">
          {experts.people.map((e) => (
            <PersonRow key={e.email} name={e.name} handle={handleOf(e)} tag={tagOf(e)} why={e.why} />
          ))}
        </ul>
      ) : (
        <EmptyLine>{noExperts(experts)}</EmptyLine>
      )}
      {experts.cut ? <EmptyLine>Read the first {experts.lines} lines the change touches.</EmptyLine> : null}
      {experts.slow && experts.people.length ? (
        <EmptyLine>git took too long: this is part of the history.</EmptyLine>
      ) : null}
      {experts.slow ? (
        <div className="px-2">
          <Button tone="secondary" size="sm" onClick={() => refetch()}>
            Try again
          </Button>
        </div>
      ) : null}
    </>
  );
}

/**
 * Who to ask about a file, in its header, compact: its owners from the repository's CODEOWNERS file,
 * or where none owns it, the people who changed its lines lately, with a clock so they don't read as
 * owners. A click opens the People tab beside the code, which says the rest.
 */
export function HeaderOwners({ path }: { path: string }) {
  const rev = useStore((s) => s.rev);
  const { data } = useQuery(ownersQuery(rev, path));
  const isUnowned = !!data && !data.owners.length;
  // git blames the file only when nobody owns it: the header has nothing else to say then.
  const people = useQuery({ ...filePeopleQuery(rev, path), enabled: isUnowned }).data;
  if (!data) return null;
  if (data.owners.length)
    return (
      <PeopleButton
        icon={<Users width={12} height={12} className="shrink-0" />}
        names={data.owners}
        said={`Owners, by ${data.rule} in ${data.file}: ${data.owners.join(", ")}`}
      />
    );
  const authors = (people?.experts.people ?? []).filter((e) => !e.role).map((e) => handleOf(e) ?? e.name);
  if (!authors.length) return null;
  return (
    <PeopleButton
      icon={<Clock width={12} height={12} className="shrink-0" />}
      names={authors}
      said={`${ownersLine(data)} Changed these lines lately: ${authors.join(", ")}`}
    />
  );
}

function PeopleButton({ icon, names, said }: { icon: ReactNode; names: string[]; said: string }) {
  return (
    <Tooltip label={said}>
      <button
        type="button"
        aria-label={said}
        onClick={() => showPane("people")}
        className="flex h-6 min-w-0 shrink items-center gap-1 rounded-control px-1.5 text-caption text-ink-3 hover:bg-hover hover:text-ink active:scale-97 @max-xl/pane:hidden"
      >
        {icon}
        <span className="truncate">{compactOwners(names)}</span>
      </button>
    </Tooltip>
  );
}
