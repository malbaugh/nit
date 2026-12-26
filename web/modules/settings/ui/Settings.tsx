import { Dialog } from "@base-ui/react/dialog";
import { Popover } from "@base-ui/react/popover";
import { docsUrl, openDocs } from "@docs/toc";
import { HotkeysProvider, useHotkeys } from "@tanstack/react-hotkeys";
import { useQuery } from "@tanstack/react-query";
import { type ReactNode, type RefObject, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { useIsAiLocked } from "~/modules/ai/license-service";
import { onDom } from "~/shared/lib/event";
import { roundFrom } from "~/shared/lib/words";
import { reasonOf } from "~/shared/server/answers";
import { api } from "~/shared/server/api";
import {
  aiRunsQuery,
  askForSettings,
  claudeAuthQuery,
  codexAuthQuery,
  githubAccountQuery,
} from "~/shared/server/query";
import { IKeybindingService, useCustomKeys } from "~/shared/services/keybinding-service";
import { INotificationService } from "~/shared/services/notification-service";
import { useService } from "~/shared/state/service";
import {
  getState,
  type SettingsPage,
  setState,
  settingsLanguageOf,
  settingsPageOf,
  settingsWord,
  useStore,
} from "~/shared/state/state";
import { IconButton } from "~/ui/Button";
import { EmptyList } from "~/ui/EmptyState";
import { Field } from "~/ui/Field";
import {
  ArrowUpRight,
  BadgeCheck,
  Bell,
  Book,
  Code,
  GitCompare,
  HalfMoon,
  InfoCircle,
  KeyCommand,
  Link,
  NavArrowLeft,
  Page,
  PlugTypeA,
  Search,
  ShieldCheck,
  Sparks,
  Terminal,
  WarningTriangle,
} from "~/ui/icons";
import { toHotkey } from "~/ui/keys";
import { POPUP } from "~/ui/Menu";
import { FRAME, NAV_ITEM, NAV_LABEL, PANEL, SIDEBAR, WINDOW } from "~/ui/marks";
import { Select } from "~/ui/Select";
import { Kbd, Tooltip } from "~/ui/Tooltip";
import { authStatus } from "../engine";
import { Find, useSettingsRepo } from "./controls/layout";
import { useConfig } from "./controls/Setting";
import { LanguageDrawer } from "./LanguageDrawer";
import { LanguageServers } from "./LanguageServers";
import { Pro } from "./LicenseSettings";
import { About } from "./pages/About";
import { Appearance } from "./pages/Appearance";
import { Ai } from "./pages/ai/Ai";
import { Commands } from "./pages/Commands";
import { Connections } from "./pages/Connections";
import { Diff } from "./pages/Diff";
import { Mcp } from "./pages/Mcp";
import { Notifications } from "./pages/Notifications";
import { Security } from "./pages/Security";

type PageEntry = { group?: string; title: string; icon: ReactNode; body: ReactNode };

/**
 * The pages in the order the list shows them, each under its group's name. About and nit Pro have
 * no group: they stand at the foot of the list.
 */
const PAGES = Object.entries({
  appearance: { group: "General", title: "Appearance", icon: <HalfMoon />, body: <Appearance /> },
  diff: { group: "General", title: "Diff", icon: <GitCompare />, body: <Diff /> },
  notifications: { group: "General", title: "Notifications", icon: <Bell />, body: <Notifications /> },
  ai: { group: "Tools", title: "AI", icon: <Sparks />, body: <Ai /> },
  mcp: { group: "Tools", title: "MCP", icon: <PlugTypeA />, body: <Mcp /> },
  "language-servers": { group: "Tools", title: "Language servers", icon: <Code />, body: <LanguageServers /> },
  security: { group: "Tools", title: "Security", icon: <ShieldCheck />, body: <Security /> },
  connections: { group: "Tools", title: "Connections", icon: <Link />, body: <Connections /> },
  commands: { group: "Tools", title: "Commands", icon: <Terminal />, body: <Commands /> },
  about: { title: "About", icon: <InfoCircle />, body: <About /> },
  pro: { title: "nit Pro", icon: <BadgeCheck />, body: <Pro /> },
} satisfies Record<SettingsPage, PageEntry>).map(([id, page]): PageEntry & { id: SettingsPage } => ({
  id: id as SettingsPage,
  ...page,
}));
const GROUPS = [...new Set(PAGES.flatMap((p) => p.group ?? []))];

/**
 * Keyboard shortcuts, in the list of pages after Commands: not a page but its own sheet, which
 * opens over Settings (Esc there comes back here).
 */
function ShortcutsLink() {
  const keybindings = useService(IKeybindingService);
  return (
    <button type="button" onClick={() => keybindings.openShortcutsSheet(true)} className={NAV_ITEM}>
      <KeyCommand />
      <span className="min-w-0 flex-1 truncate">Keyboard shortcuts</span>
      <span className="-mr-1">
        <Kbd action="shortcuts" quiet />
      </span>
    </button>
  );
}

/** The docs, after Keyboard shortcuts: the site, in a tab of its own, at its page on Settings. */
function DocsLink() {
  return (
    <a href={docsUrl("settings")} target="_blank" rel="noopener" className={NAV_ITEM}>
      <Book />
      <span className="min-w-0 flex-1 truncate">Docs</span>
      <span className="-mr-1">
        <Kbd action="docs" quiet />
      </span>
    </a>
  );
}

/** The pages that want something from you, each as a dot beside its name in the sidebar. */
function useAttention(open: boolean): Partial<Record<SettingsPage, string>> {
  const p = useStore((s) => s.prefs);
  const isLocked = useIsAiLocked();
  const claude = useQuery({ ...claudeAuthQuery, enabled: open }).data ?? null;
  const codex = useQuery({ ...codexAuthQuery, enabled: open }).data ?? null;
  const runs = useQuery({ ...aiRunsQuery, enabled: open }).data;
  const { review } = useSettingsRepo();
  const github = useQuery({ ...githubAccountQuery(review), enabled: open }).data;
  const chosen = runs?.chosen;
  // Another agent's sign-in is its own: only a missing command is nit's to point out.
  const ai = !chosen
    ? { ok: true, text: "" }
    : chosen.runs === "acp"
      ? { ok: !!p.acpAgent || !!p.acpCommand.trim(), text: "The agent has no command" }
      : chosen.runs === "nit"
        ? { ok: runs.runs !== null, text: "No API key is saved" }
        : chosen.runs === "claude"
          ? authStatus("Claude Code", claude, chosen.key !== null)
          : authStatus("Codex", codex, chosen.key !== null);
  return {
    ai: ai.ok ? undefined : ai.text,
    connections: github && !github.login ? "GitHub isn't signed in" : undefined,
    pro: isLocked ? "AI features are off" : undefined,
  };
}

/**
 * config.toml, at the foot of the list of pages: a click opens it in your editor. When nit found
 * something wrong in it, a red mark beside it says so and its popover says what, by line.
 */
function ConfigFile() {
  const notifications = useService(INotificationService);
  const config = useConfig();
  const open = () =>
    api.openConfig().then(
      () => notifications.info("Opened config.toml in your editor"),
      (e) => notifications.error("Couldn't open config.toml", { why: reasonOf(e) }),
    );
  return (
    <div className="flex shrink-0 items-center gap-0.5">
      <Tooltip label={`Open ${config?.file ?? "config.toml"} in your editor`} side="top">
        <button
          type="button"
          aria-label="Open the settings file"
          onClick={() => void open()}
          className={`${NAV_ITEM} min-w-0 flex-1`}
        >
          <Page />
          <span className="min-w-0 flex-1 truncate font-mono text-caption @max-[720px]/settings:hidden">
            config.toml
          </span>
          <ArrowUpRight className="text-ink-3 @max-[720px]/settings:hidden" />
        </button>
      </Tooltip>
      {(config?.problems ?? []).length ? (
        <Popover.Root>
          <Popover.Trigger
            openOnHover
            delay={150}
            closeDelay={80}
            aria-label={`${(config?.problems ?? []).length} problems in the settings file`}
            className="flex size-7 shrink-0 items-center justify-center rounded-control text-red hover:bg-hover"
          >
            <WarningTriangle width={14} height={14} />
          </Popover.Trigger>
          <Popover.Portal>
            <Popover.Positioner side="top" align="start" sideOffset={6} collisionPadding={12} className="z-[60]">
              <Popover.Popup className={`${POPUP} w-[min(320px,calc(100vw-24px))] p-1`}>
                <ul>
                  {(config?.problems ?? []).map((p) => (
                    <li key={`${p.key}:${p.line}:${p.message}`} className="flex gap-2 px-2 py-1.5 text-caption">
                      <span className="w-9 shrink-0 font-mono text-micro text-ink-3 tabular-nums">
                        {p.line ? `:${p.line}` : ""}
                      </span>
                      <span className="min-w-0 text-ink-2">
                        {p.key ? <span className="font-mono text-micro text-ink">{p.key} </span> : null}
                        {p.message}
                      </span>
                    </li>
                  ))}
                </ul>
              </Popover.Popup>
            </Popover.Positioner>
          </Popover.Portal>
        </Popover.Root>
      ) : null}
    </div>
  );
}

/**
 * Settings' own keys, in a scope that has the keyboard to itself while Settings is open: none of
 * the review's keys or the palette's reach past it. Up and down walk the pages from the search
 * field and from the list; Esc clears a search before it closes Settings; ⌘, closes it again.
 * Mounted inside the dialog, so its targets exist when it registers.
 */
function Keys({
  side,
  search,
  pages,
  typed,
  clear,
  walk,
  close,
}: {
  side: RefObject<HTMLElement | null>;
  search: RefObject<HTMLInputElement | null>;
  pages: RefObject<HTMLElement | null>;
  typed: boolean;
  clear: () => void;
  walk: (d: number, focus: boolean) => void;
  close: () => void;
}) {
  // One registration a key: from the list focus moves with the page, from the search field it stays.
  const step = (d: number) => () => walk(d, !!pages.current?.contains(document.activeElement));
  // In the capture phase: the dialog stops arrow keys on their way up, and would close on Esc.
  const inSide = { target: side, ignoreInputs: false, capture: true } as const;
  const keybindings = useService(IKeybindingService);
  // Drawn again when your keys change, so the three below follow them.
  useCustomKeys();
  // Three of the page's actions, by the keys they have now: Settings holds the keyboard, so it binds them too.
  const own = (id: string, callback: () => void) =>
    keybindings.keysOf(id).map((k) => ({ hotkey: toHotkey(k), callback, options: { ignoreInputs: false } }));
  useHotkeys([
    ...own("settings", close),
    ...own("docs", () => openDocs("settings")),
    ...own("shortcuts", () => keybindings.openShortcutsSheet(true)),
    { hotkey: "ArrowDown", callback: step(1), options: inSide },
    { hotkey: "ArrowUp", callback: step(-1), options: inSide },
    // Before the dialog hears it: the first Esc empties the field, the next one closes Settings.
    {
      hotkey: "Escape",
      callback: clear,
      options: { target: search, ignoreInputs: false, capture: true, enabled: typed, stopPropagation: true },
    },
  ]);
  return null;
}

/**
 * Settings: every page on one long scroll, in a panel set into the window, and the list of them beside
 * it, which follows the scroll and goes to the one you pick. Typing in the search leaves
 * the matching rows. Every change applies at once and is saved for
 * every review. In a narrow window the list of pages becomes a menu in a bar across the top.
 */
export function SettingsDialog({
  standalone,
}: {
  /**
   * Settings as its own page (`/settings`): always open, and closing it leaves the page. Its
   * page is in that address (`?page=`), as a review's Settings has it in the review's.
   */
  standalone?: { close: () => void; page?: string; go: (page: string) => void };
} = {}) {
  const open = useStore((s) => s.settingsOpen) || !!standalone;
  // The page is part of the address, so Back, Forward and a reload keep it. On its own page the
  // address holds it and the store follows; a link to a page ("nit Pro") sets the store, and the
  // address follows that.
  const page = useStore((s) => s.settingsPage);
  // A language open in its drawer, over Language servers.
  const language = useStore((s) => (s.settingsPage === "language-servers" ? s.settingsLanguage : null));
  const goStandalone = standalone?.go;
  const standalonePage = standalone ? settingsPageOf(standalone.page) : null;
  const standaloneLanguage = standalone ? settingsLanguageOf(standalone.page) : null;
  const setPage = (id: SettingsPage) =>
    goStandalone ? goStandalone(id) : setState({ settingsPage: id, settingsLanguage: null });
  useEffect(() => {
    if (standalonePage) setState({ settingsPage: standalonePage, settingsLanguage: standaloneLanguage });
  }, [standalonePage, standaloneLanguage]);
  const followLink = useEffectEvent(() => {
    const { settingsPage, settingsLanguage } = getState();
    const linked = settingsWord(settingsPage, settingsLanguage);
    if (goStandalone && standalonePage && linked !== settingsWord(standalonePage, standaloneLanguage))
      goStandalone(linked);
  });
  // A link (Settings → Pro from a toast, a language's drawer) changes the stored page: the standalone page goes there too.
  // biome-ignore lint/correctness/useExhaustiveDependencies: run when the stored page changes; what it reads is read then
  useEffect(() => followLink(), [page, language]);
  const [filter, setFilter] = useState("");
  const search = useRef<HTMLInputElement>(null);
  const pages = useRef<HTMLElement>(null);
  const side = useRef<HTMLElement>(null);
  // The dialog puts it on the page after this first runs: state, so what scrolls it hears when it is there.
  const [main, setMain] = useState<HTMLElement | null>(null);
  const query = filter.trim().toLowerCase();
  const attention = useAttention(open);
  const { shown, show } = usePageScroll(query ? null : main, page);

  // Closed any way (Back too), the next time starts with every page.
  const [wasOpen, setWasOpen] = useState(open);
  if (open !== wasOpen) {
    setWasOpen(open);
    setFilter("");
  }

  // Every answer is asked for as Settings opens, so no page arrives late, and the settings file is
  // read again: you may have edited it by hand. A save reads it once it lands (preferences-service.ts).
  const { review } = useSettingsRepo();
  useEffect(() => {
    if (!open) return;
    void askForSettings(review);
  }, [open, review]);

  const community = useIsAiLocked();
  const go = (id: SettingsPage) => {
    if (id !== page || language) setPage(id);
    show(id);
    setFilter("");
  };
  const close = () => {
    if (standalone) return standalone.close();
    setState({ settingsOpen: false });
  };
  /** What every row that opens a page shares. */
  const item = (id: SettingsPage) => ({
    id: `settings-nav-${id}`,
    type: "button" as const,
    tabIndex: shown === id ? 0 : -1,
    "aria-current": !query && shown === id ? ("page" as const) : undefined,
    onClick: () => go(id),
  });
  /** The page before or after this one; from the list itself, focus goes with it. */
  const walk = (d: number, focus: boolean) => {
    const next =
      PAGES[
        roundFrom(
          PAGES.length,
          PAGES.findIndex((p) => p.id === shown),
          d,
        )
      ].id;
    go(next);
    if (focus) document.getElementById(`settings-nav-${next}`)?.focus();
  };

  return (
    <Dialog.Root
      open={open}
      // Settings fills the window, so no press is outside it. Without this, a click while a theme
      // cross-fades lands on the fade's snapshot of the page, which the dialog takes for outside.
      disablePointerDismissal
      onOpenChange={(o) => {
        if (!o) close();
      }}
    >
      <Dialog.Portal>
        {/* No backdrop and no transition: it is a page, and ⌘, is pressed too often to wait for one. */}
        <Dialog.Popup
          data-modal
          initialFocus={search}
          className="@container/settings fixed inset-0 z-50 outline-none"
          data-look="roomy"
        >
          <Dialog.Title className="sr-only">Settings</Dialog.Title>
          <HotkeysProvider scope="settings" exclusive>
            <Keys
              side={side}
              search={search}
              pages={pages}
              typed={!!filter}
              clear={() => setFilter("")}
              walk={walk}
              close={close}
            />
          </HotkeysProvider>
          <div className={WINDOW}>
            <div className={FRAME}>
              <aside ref={side} className={SIDEBAR}>
                <header className="flex h-7 shrink-0 items-center gap-1 @[720px]/settings:mb-2.5">
                  <IconButton label="Close Settings" keys="Esc" onClick={close}>
                    <NavArrowLeft />
                  </IconButton>
                  <span className="text-body font-semibold text-ink @max-[720px]/settings:hidden">Settings</span>
                </header>
                <div className="shrink-0 @[720px]/settings:hidden">
                  <Select
                    label="Page"
                    value={PAGES.find((p) => p.id === shown)?.id ?? page}
                    options={PAGES.map((p) => ({ value: p.id, label: p.title }))}
                    onChange={go}
                  />
                </div>
                <Field
                  icon={<Search />}
                  className="min-w-0 flex-1 @[720px]/settings:mb-3 @[720px]/settings:flex-none"
                  ref={search}
                  value={filter}
                  onChange={(e) => setFilter(e.target.value)}
                  placeholder="Search settings"
                  aria-label="Search settings"
                  spellCheck={false}
                  autoComplete="off"
                />
                {/* In a narrow window only the settings file is left of this, in the bar. */}
                <nav
                  ref={pages}
                  aria-label="Settings pages"
                  className="flex min-h-0 flex-1 flex-col overflow-y-auto overscroll-y-none @max-[720px]/settings:contents"
                >
                  {GROUPS.map((group) => (
                    <div key={group} className="mb-3 flex shrink-0 flex-col gap-px @max-[720px]/settings:hidden">
                      <div className={NAV_LABEL}>{group}</div>
                      {PAGES.filter((p) => p.group === group).map((p) => (
                        <button key={p.id} {...item(p.id)} className={NAV_ITEM}>
                          {p.icon}
                          <span className="min-w-0 flex-1 truncate">{p.title}</span>
                          {attention[p.id] ? (
                            <span title={attention[p.id]} className="size-1.5 shrink-0 rounded-full bg-orange">
                              <span className="sr-only">{attention[p.id]}</span>
                            </span>
                          ) : null}
                        </button>
                      ))}
                    </div>
                  ))}
                  <div className="mt-auto flex shrink-0 flex-col gap-px @max-[720px]/settings:contents">
                    <span className="contents @max-[720px]/settings:hidden">
                      <button {...item("about")} className={NAV_ITEM}>
                        <InfoCircle />
                        <span className="min-w-0 flex-1 truncate">About</span>
                      </button>
                      <ShortcutsLink />
                      <DocsLink />
                    </span>
                    <ConfigFile />
                    <button {...item("pro")} className={`${NAV_ITEM} @max-[720px]/settings:hidden`}>
                      <BadgeCheck />
                      <span className="min-w-0 flex-1 truncate">{community ? "Upgrade to Pro" : "nit Pro"}</span>
                    </button>
                  </div>
                </nav>
              </aside>
              <main
                key={query ? "search" : "all"}
                ref={setMain}
                className={`group/main @container/page flex-1 scrolls pb-16 ${PANEL}`}
              >
                <Find value={query}>
                  {PAGES.map((p) => (
                    <div key={p.id} data-settings-page={p.id}>
                      {p.body}
                    </div>
                  ))}
                </Find>
                {query ? (
                  <div className="group-has-data-row/main:hidden">
                    <EmptyList title={`No setting matches “${filter.trim()}”`} />
                  </div>
                ) : null}
              </main>
              <LanguageDrawer id={language} />
            </div>
          </div>
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  );
}

/** Where a page's bar sits once you've scrolled into the page. */
const REACHED = 48;

/** What you do to scroll by hand: from then on the list follows the scroll. */
const BY_HAND = ["wheel", "touchmove", "pointerdown", "keydown"] as const;

const pagesIn = (scroller: HTMLElement) => [...scroller.querySelectorAll<HTMLElement>("[data-settings-page]")];

/**
 * Settings is one long page: `wanted` scrolls to its part, and the part you've scrolled to is `shown`.
 * Until you scroll by hand, the part asked for stays at the top while the answers above it come in
 * and change their height. `scroller` is null until it is on the page, and while a search has it.
 */
export function usePageScroll(scroller: HTMLElement | null, wanted: string) {
  const [shown, setShown] = useState(wanted);
  // A new object each time, so asking for the part you left again scrolls back to it.
  const [asked, setAsked] = useState({ page: wanted });
  const held = useRef(true);

  useLayoutEffect(() => {
    const target = scroller?.querySelector<HTMLElement>(`[data-settings-page="${asked.page}"]`);
    if (!scroller || !target) return;
    held.current = true;
    const jump = () => {
      if (held.current) scroller.scrollTo({ top: target.offsetTop });
    };
    jump();
    const resized = new ResizeObserver(jump);
    for (const page of pagesIn(scroller)) resized.observe(page);
    return () => resized.disconnect();
  }, [scroller, asked]);

  useEffect(() => {
    if (!scroller) return;
    const release = () => {
      held.current = false;
    };
    const follow = () => {
      if (held.current) return;
      const pages = pagesIn(scroller);
      // At the end the last part is the one on screen, though it may be too short to reach the top.
      const isAtEnd = scroller.scrollTop + scroller.clientHeight >= scroller.scrollHeight - 1;
      const at = isAtEnd ? pages.at(-1) : pages.findLast((p) => p.offsetTop <= scroller.scrollTop + REACHED);
      if (at?.dataset.settingsPage) setShown(at.dataset.settingsPage);
    };
    const listening = BY_HAND.map((type) => onDom(scroller, type, release, { passive: true }));
    listening.push(onDom(scroller, "scroll", follow, { passive: true }));
    return () => {
      for (const l of listening) l.dispose();
    };
  }, [scroller]);

  const show = (page: string) => {
    setShown(page);
    setAsked({ page });
  };
  // Back, Forward and a link into Settings ask through the address.
  const [address, setAddress] = useState(wanted);
  if (address !== wanted) {
    setAddress(wanted);
    if (wanted !== asked.page) show(wanted);
  }
  return { shown, show };
}
