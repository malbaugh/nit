import { useHotkeys } from "@tanstack/react-hotkeys";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { getRouteApi, useNavigate } from "@tanstack/react-router";
import { useEffect, useMemo, useRef, useState } from "react";
import { openDocs } from "../docs/links";
import { api, type RecentReview } from "../platform/api";
import { IClipboardService } from "../platform/clipboardService";
import { reasonOf } from "../platform/errors";
import { ILoginOfferService } from "../platform/loginOfferService";
import { INotificationService } from "../platform/notificationService";
import { aboutQuery, launchpadQuery, waitingQuery } from "../platform/query";
import { IUpdateService } from "../platform/updateService";
import { useService } from "../platform/useService";
import { ConnectionBar } from "../review/ConnectionBar";
import { useUpdateProgress } from "../settings/useUpdateProgress";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { Field } from "../ui/Field";
import { IconButton } from "../ui/IconButton";
import { GitBranch, Refresh, Search, Undo } from "../ui/icons";
import { Kbd } from "../ui/Kbd";
import { FRAME, PANEL, WINDOW } from "../ui/nav";
import { Tooltip } from "../ui/Tooltip";
import { branchOf, type Entry, entries, fold, isIn, type Place } from "./entries";
import { useHomeChoices } from "./homeChoices";
import { EntryRow, Group } from "./ListRows";
import { Peek } from "./Peek";
import { nameOf, Places } from "./Places";
import { ago } from "./rows";
import { useRefresh } from "./useRefresh";

const route = getRouteApi("/");

/**
 * nit's home: the pull requests waiting for you, the reviews open now, then every one nit remembers.
 * The sidebar narrows the list to a queue or a repository; Space shows a review beside it before
 * you open it.
 */
export function Launchpad() {
  const notifications = useService(INotificationService);
  const clipboard = useService(IClipboardService);
  const choices = useHomeChoices();
  const reviews = useQuery(launchpadQuery);
  const waiting = useQuery(waitingQuery);
  // A review hears of a newer nit on its live connection; this page has none, so it asks.
  const about = useQuery(aboutQuery).data;
  const updates = useService(IUpdateService);
  useUpdateProgress();
  useEffect(() => {
    if (about) updates.applyStatus(about);
  }, [about, updates]);
  const loginOffer = useService(ILoginOfferService);
  useEffect(() => {
    if (about) void loginOffer.offer(about);
  }, [about, loginOffer]);
  const [filter, setFilter] = useState("");
  // The row you are on, by what it is: the list is read again while you look at it, and a pull
  // request that arrives above must not put another under your Enter.
  const [activeKey, setActiveKey] = useState<string | null>(null);
  // The row last shown active, so one that leaves the list (archived) hands its place to the next.
  const [lastAt, setLastAt] = useState(0);
  const [opening, setOpening] = useState<string | null>(null);
  // The one the preview shows. It changes when you ask, never because the pointer passed a row.
  const [previewKey, setPreviewKey] = useState<string | null>(null);
  // The branches whose older reviews are listed too.
  const [unfolded, setUnfolded] = useState<ReadonlySet<string>>(new Set());
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const place = route.useSearch();
  const input = useRef<HTMLInputElement>(null);
  const list = useRef<HTMLDivElement>(null);

  const all = entries(reviews.data?.reviews ?? [], waiting.data?.pullRequests ?? [], waiting.data?.changed ?? []);
  // A repository you archived is in no list but its own.
  const { archived } = choices;
  const listed = useMemo(() => all.filter((e) => !archived.includes(e.repo)), [all, archived]);
  const known = new Map(reviews.data?.reviews.map((r) => [r.id, r]));

  const setArchived = async (r: RecentReview, archived: boolean) => {
    try {
      await api.archiveReview(r.id, archived);
    } catch (err) {
      notifications.error((err as Error).message);
      return;
    }
    await queryClient.invalidateQueries({ queryKey: launchpadQuery.queryKey });
    if (archived) notifications.info(`Archived ${r.title ?? r.branch}`, () => void setArchived(r, false));
  };
  const setRepoArchived = (repo: string, isArchived: boolean) => {
    choices.setArchived(repo, isArchived);
    if (!isArchived) return;
    if (place.repo === repo) go({});
    notifications.info(`Archived ${nameOf({ repo }, all)}`, () => choices.setArchived(repo, false));
  };
  const archiveReviews = async (repo: string) => {
    const of = all.flatMap((e) =>
      e.kind === "review" && e.repo === repo && !e.review.archived && !e.review.running ? [e.review.id] : [],
    );
    const set = async (archived: boolean) => {
      const done = await Promise.allSettled(of.map((id) => api.archiveReview(id, archived)));
      await queryClient.invalidateQueries({ queryKey: launchpadQuery.queryKey });
      const failed = done.find((d) => d.status === "rejected");
      if (failed) notifications.error((failed.reason as Error).message);
      return !failed;
    };
    if (await set(true))
      notifications.info(
        `Archived ${of.length} ${of.length === 1 ? "review" : "reviews"} of ${nameOf({ repo }, all)}`,
        () => void set(false),
      );
  };
  const toggleOlder = (branch: string) =>
    setUnfolded((was) => {
      const now = new Set(was);
      if (!now.delete(branch)) now.add(branch);
      return now;
    });
  const archive = (e: Entry | undefined) =>
    e?.kind === "review" ? void setArchived(e.review, !e.review.archived) : undefined;
  const shown = useMemo(() => {
    const words = filter.toLowerCase().split(/\s+/).filter(Boolean);
    const here = (place.repo ? all : listed).filter((e) => isIn(e, place));
    return words.length ? here.filter((e) => words.every((w) => e.text.includes(w))) : fold(here, unfolded);
  }, [all, listed, place, filter, unfolded]);
  // What you are looking at is read first. One whose folder is gone has nothing to read.
  const readable = [...shown, ...listed].flatMap((e) => {
    const r = e.kind === "review" ? e.review : e.pr.review ? known.get(e.pr.review) : undefined;
    return r && !r.reopen && (!r.archived || shown.includes(e)) ? [r.id] : [];
  });
  const { refresh, isRefreshing, says } = useRefresh([...new Set(readable)]);
  const found = shown.findIndex((e) => e.key === activeKey);
  // One that left the list (archived) leaves its place to the next.
  const at = found !== -1 ? found : activeKey === null ? 0 : Math.min(lastAt, Math.max(0, shown.length - 1));
  if (at !== lastAt) setLastAt(at);
  const setActive = (index: number) => setActiveKey(shown[index]?.key ?? null);

  const go = (to: Place) => {
    setActiveKey(null);
    setPreviewKey(null);
    list.current?.scrollTo({ top: 0 });
    void navigate({ to: "/", search: to });
  };

  // One at a time: the slower would take you away from the one you got. Meanwhile the list says
  // which one is opening and the others don't take a click.
  const open = async (e: Entry | undefined) => {
    if (!e || opening) return;
    const id = e.kind === "review" ? e.review.id : e.pr.review;
    // One whose folder is gone is checked out again, as one nit has no review of is checked out.
    const clone = e.kind === "review" ? e.review.reopen : e.pr.clone;
    if (id && !(e.kind === "review" && clone)) return void location.assign(`/r/${id}/`);
    if (!clone) return void (e.kind === "waiting" && window.open(e.pr.url, "_blank", "noreferrer"));
    const number = e.kind === "review" ? e.review.pr : e.pr.number;
    setOpening(e.key);
    try {
      const { id } = await api.openReview(clone, String(number));
      location.assign(`/r/${id}/`);
    } catch (err) {
      setOpening(null);
      notifications.error(`#${number} didn't open`, { why: reasonOf(err), again: () => void open(e) });
    }
  };
  const preview = (e: Entry | undefined) => setPreviewKey(!e || e.key === previewKey ? null : e.key);

  // The keyboard drives the list from anywhere on the page; typing goes to the filter, and the
  // arrows, Enter and Esc work from inside it too.
  const move = (to: number) => {
    const n = shown.length;
    if (!n) return;
    const next = (to + n) % n;
    setActive(next);
    if (previewKey) setPreviewKey(shown[next].key);
    list.current?.querySelectorAll<HTMLElement>("[data-row]")[next]?.scrollIntoView({ block: "nearest" });
  };
  const inFilter = { ignoreInputs: false } as const;
  useHotkeys([
    { hotkey: "ArrowDown", callback: () => move(at + 1), options: inFilter },
    { hotkey: "ArrowUp", callback: () => move(at - 1), options: inFilter },
    { hotkey: "J", callback: () => move(at + 1) },
    { hotkey: "K", callback: () => move(at - 1) },
    {
      hotkey: "Enter",
      // On a button or a row with the focus, Enter is its own.
      callback: (e) => {
        if (document.activeElement?.closest("a, button")) return;
        e.preventDefault();
        void open(shown[at]);
      },
      options: { ...inFilter, preventDefault: false },
    },
    {
      hotkey: "Space",
      // A row's own button, or one in the bar, keeps its Space.
      callback: (e) => {
        if (document.activeElement?.closest("button:not([data-row])")) return;
        e.preventDefault();
        preview(shown[at]);
      },
      options: { preventDefault: false },
    },
    { hotkey: "Escape", callback: () => setPreviewKey(null) },
    { hotkey: "Mod+Z", callback: () => notifications.undoLast() },
    { hotkey: "R", callback: () => void refresh() },
    { hotkey: "E", callback: () => archive(shown[at]) },
    { hotkey: "/", callback: () => input.current?.focus() },
    { hotkey: "Mod+,", callback: () => void navigate({ to: "/settings" }), options: inFilter },
    { hotkey: "F1", callback: () => openDocs(), options: inFilter },
    {
      hotkey: "Escape",
      callback: () => {
        setFilter("");
        input.current?.blur();
      },
      options: { ...inFilter, target: input },
    },
  ]);

  if (reviews.isError)
    return (
      <EmptyState
        icon={<GitBranch />}
        title="nit can't list your reviews"
        body={reviews.error.message}
        actions={
          <Button tone="primary" onClick={() => reviews.refetch()}>
            Try again
          </Button>
        }
      />
    );

  // `hidden`: the group's reviews that are folded away, counted with the rest.
  const groups: { title: string; hidden: number; rows: { e: Entry; index: number }[] }[] = [];
  shown.forEach((e, index) => {
    if (groups.at(-1)?.title !== e.group) groups.push({ title: e.group, hidden: 0, rows: [] });
    const group = groups[groups.length - 1];
    group.rows.push({ e, index });
    if (e.kind === "review" && e.older && !unfolded.has(branchOf(e.review))) group.hidden += e.older;
  });
  const failed = waiting.data?.failed ?? [];
  const read = waiting.dataUpdatedAt && !failed.length ? ago(waiting.dataUpdatedAt) : null;
  const empty = reviews.data && !all.length && !waiting.isPending;

  const on = shown.find((e) => e.key === previewKey);
  const title = nameOf(place, all);
  // Every queue but the one for review is one group: its name would say the title again.
  const isWhole = !!place.show && place.show !== "review";
  const isPlain = !place.show && !place.repo && all.length > 0;
  const isAllArchived = isPlain && !all.some((e) => isIn(e, place));
  const isEveryRepoArchived = isPlain && !isAllArchived && !listed.some((e) => isIn(e, place));
  return (
    <main data-look="roomy" className={WINDOW}>
      <div className={FRAME}>
        <Places
          all={all}
          listed={listed}
          archived={archived}
          folded={choices.folded}
          place={place}
          asking={waiting.isPending}
          version={reviews.data?.version}
          onGo={go}
          onArchive={setRepoArchived}
          onFold={choices.setFolded}
          onArchiveReviews={(repo) => void archiveReviews(repo)}
          onCopy={(path) => clipboard.copy(path, "the path")}
          onSettings={() => void navigate({ to: "/settings" })}
        />
        <section aria-label="Reviews" className={`@container/list flex flex-1 flex-col ${PANEL}`}>
          <header className="flex h-11 shrink-0 items-center gap-3 pr-3 pl-4.5 @max-[720px]/frame:px-2">
            <h2 className="min-w-0 truncate text-body font-medium text-ink @max-[720px]/frame:sr-only">{title}</h2>
            {place.repo && archived.includes(place.repo) ? (
              <Button size="sm" onClick={() => setRepoArchived(place.repo as string, false)}>
                <Undo /> Bring back
              </Button>
            ) : null}
            <ConnectionBar />
            <span className="flex-1 @max-[720px]/frame:hidden" />
            {failed.length && !isRefreshing ? (
              <Tooltip label={failed.map((f) => `${f.host}: ${f.why}`).join("\n")}>
                <span className="shrink-0 text-caption text-orange-ink">GitHub didn't answer</span>
              </Tooltip>
            ) : null}
            <output className="shrink-0 text-caption text-ink-3 tabular-nums empty:hidden @max-[720px]/frame:sr-only">
              {says}
            </output>
            <span className="flex min-w-0 items-center gap-1 @max-[720px]/frame:flex-1">
              <Field
                ref={input}
                icon={<Search width={14} height={14} />}
                value={filter}
                onChange={(e) => {
                  setFilter(e.target.value);
                  setActiveKey(null);
                }}
                placeholder="Filter reviews"
                aria-label="Filter reviews"
                spellCheck={false}
                trailing={filter ? null : <Kbd k="/" quiet />}
                className="w-60 min-w-0 @max-[720px]/frame:flex-1"
              />
              <IconButton
                label={read ? `Refresh · read ${read === "now" ? "just now" : `${read} ago`}` : "Refresh"}
                keys="r"
                loading={isRefreshing}
                onClick={() => void refresh()}
              >
                <Refresh />
              </IconButton>
            </span>
          </header>
          {empty ? (
            <div className="flex flex-1 flex-col items-center justify-center px-4 pb-20 text-center">
              <p className="text-reading font-medium text-ink">No reviews yet</p>
              <p className="mt-1 text-body text-ink-3">Start one from a repository on a branch with changes.</p>
              <code className="mt-4 rounded-control bg-field px-3 py-1.5 font-mono text-body text-ink-2">
                cd your-repo && nit
              </code>
            </div>
          ) : shown.length ? (
            <div ref={list} aria-busy={!!opening || undefined} className="min-h-0 flex-1 scrolls pb-4">
              {groups.map((g) => (
                <Group key={g.title} title={g.title} count={g.rows.length + g.hidden} isWhole={isWhole}>
                  {g.rows.map(({ e, index }) => (
                    <EntryRow
                      key={e.key}
                      e={e}
                      review={e.kind === "waiting" && e.pr.review ? known.get(e.pr.review) : undefined}
                      active={index === at}
                      shown={e.key === on?.key}
                      opening={opening === e.key}
                      unfolded={e.kind === "review" && unfolded.has(branchOf(e.review))}
                      onPoint={setActiveKey}
                      onPreview={preview}
                      onArchive={archive}
                      onOpen={open}
                      onToggleOlder={toggleOlder}
                    />
                  ))}
                </Group>
              ))}
            </div>
          ) : (
            <Nothing
              says={
                isAllArchived
                  ? "Every review is archived"
                  : isEveryRepoArchived
                    ? "Every repository with reviews is archived"
                    : filter
                      ? `Nothing in ${title} matches “${filter}”`
                      : `Nothing in ${title}`
              }
              action={
                isAllArchived
                  ? "Show archived"
                  : isEveryRepoArchived
                    ? "Bring them back"
                    : filter
                      ? "Clear the filter"
                      : "Show all reviews"
              }
              onAct={() =>
                isAllArchived
                  ? go({ show: "archived" })
                  : isEveryRepoArchived
                    ? choices.bringAllBack()
                    : filter
                      ? setFilter("")
                      : go({})
              }
            />
          )}
        </section>
        {on ? (
          <section
            aria-label="The review you are on"
            className={`flex w-110 shrink-0 @max-5xl/frame:absolute @max-5xl/frame:inset-y-0 @max-5xl/frame:right-0 @max-5xl/frame:z-30 @max-5xl/frame:max-w-full @max-5xl/frame:shadow-pop ${PANEL}`}
          >
            <Peek
              entry={on}
              review={on.kind === "review" ? on.review : on.pr.review ? known.get(on.pr.review) : undefined}
              opening={opening === on.key}
              onOpen={() => void open(on)}
              onArchive={() => archive(on)}
              onClose={() => setPreviewKey(null)}
            />
          </section>
        ) : null}
      </div>
    </main>
  );
}

/** A place or a filter with no row, and the way back to the ones there are. */
const Nothing = ({ says, action, onAct }: { says: string; action: string; onAct: () => void }) => (
  <div className="flex flex-1 flex-col items-center justify-center gap-3 px-4 pb-20 text-center">
    <p className="text-body text-ink-3">{says}</p>
    <Button onClick={onAct}>{action}</Button>
  </div>
);
