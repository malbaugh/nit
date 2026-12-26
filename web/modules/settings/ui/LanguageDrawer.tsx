import { useActor } from "@xstate/react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";
import { createAsyncLogic } from "xstate";
import type { ReadProviders } from "~/modules/symbols/ui/server-controls";
import { reasonOf } from "~/shared/server/answers";
import type { ServerSaving } from "~/shared/server/api";
import type { Language, Linter, YourServer } from "~/shared/server/nit";
import { useService } from "~/shared/state/service";
import { Button, IconButton } from "~/ui/Button";
import { EmptyLine } from "~/ui/EmptyState";
import { EditPencil, Plus, Trash, Undo, Xmark } from "~/ui/icons";
import { SidePanel, SidePanelBody } from "~/ui/SidePanel";
import { useConfirm, useWork } from "~/ui/use-work";
import { languageDrawerMachine, type Purpose } from "../language-drawer-machine";
import {
  choicesOf,
  commandLine,
  formOf,
  ILanguageServersService,
  linterChoicesOf,
  newForm,
  type ServerChoice,
} from "../language-servers-service";
import { Unread } from "./controls/CheckAgain";
import { Pending, Section, useSettingsRepo } from "./controls/layout";
import {
  chosenName,
  LanguageIcon,
  Lines,
  nameOf,
  openLanguage,
  ServerLine,
  useLanguageServers,
} from "./LanguageServers";
import { ServerForm } from "./ServerForm";

/**
 * One language, in a drawer over Settings → Language servers: the server that answers for it
 * (nit's choice, another nit knows, or one of yours), and your servers that lint its files beside
 * it. What you choose is yours, in config.toml; each repository still turns a server on or off.
 */
export function LanguageDrawer({ id }: { id: string | null }) {
  const { review } = useSettingsRepo();
  const { q } = useLanguageServers(review);
  // The language stays drawn while the drawer leaves.
  const [shown, setShown] = useState(id);
  if (id !== null && id !== shown) setShown(id);
  const language = shown ? q.data?.languages.find((l) => l.id === shown) : undefined;
  return (
    <SidePanel
      open={id !== null}
      onOpenChange={(isOpen) => !isOpen && openLanguage(null)}
      title={language ? nameOf(language) : (shown ?? "")}
      about={
        language
          ? `Files: ${Object.keys(language.files)
              .map((f) => `.${f}`)
              .join(" ")}`
          : undefined
      }
      width="w-[560px]"
    >
      <SidePanelBody className="px-5 pt-1 pb-6">
        <div data-look="roomy" className="@container/settings">
          {shown ? <LanguageBody key={shown} id={shown} /> : null}
        </div>
      </SidePanelBody>
    </SidePanel>
  );
}

function LanguageBody({ id }: { id: string }) {
  const { review } = useSettingsRepo();
  const { q, read } = useLanguageServers(review);
  const service = useService(ILanguageServersService);
  // The repository a save is for, as it is when it is sent.
  const at = useRef(review);
  useLayoutEffect(() => {
    at.current = review;
  });
  const [machine] = useState(() =>
    languageDrawerMachine.provide({
      actors: {
        save: createAsyncLogic<unknown, ServerSaving>({ run: ({ input }) => service.save(input, at.current) }),
      },
    }),
  );
  const [now, send] = useActor(machine);
  const language = q.data?.languages.find((l) => l.id === id);
  const yours = q.data?.yours ?? [];

  if (q.isError)
    return (
      <Section>
        <Unread label="Language servers" find="lsp language server" onCheck={() => void q.refetch()} />
      </Section>
    );
  if (!q.data)
    return (
      <Section>
        <Pending labels={["Server", "Linters"]} />
      </Section>
    );
  if (!language)
    return (
      <Section>
        <p data-row className="py-2 text-body text-ink-2">
          nit has no language “{id}” now: it may have come from a config.toml that changed.
        </p>
      </Section>
    );

  const { purpose, was, error } = now.context;
  if (now.matches("writing") || now.matches("saving")) {
    const editing = was ? yours.find((s) => s.id === was) : undefined;
    return (
      <ServerForm
        language={was ? null : language}
        initial={editing ? formOf(editing) : newForm(language)}
        was={was}
        purpose={purpose}
        error={error}
        isSaving={now.matches("saving")}
        review={review}
        onSave={(saving) => send({ type: "SAVE", saving })}
        onCancel={() => send({ type: "CANCEL" })}
      />
    );
  }

  const add = (purpose: Purpose) => send({ type: "ADD", purpose });
  const edit = (id: string, purpose: Purpose) => send({ type: "EDIT", id, purpose });
  return (
    <>
      <ServerSection language={language} yours={yours} review={review} read={read} onAdd={add} onEdit={edit} />
      {language.nitsChoice !== null ? (
        <LintersSection
          language={language}
          yours={yours}
          review={review}
          read={read}
          isPicking={now.matches("picking")}
          onPick={() => send({ type: "PICK_LINTER" })}
          onCancel={() => send({ type: "CANCEL" })}
          onAdd={add}
          onEdit={edit}
        />
      ) : null}
    </>
  );
}

/** The server that answers for the language, and the choice of it. */
function ServerSection({
  language,
  yours,
  review,
  read,
  onAdd,
  onEdit,
}: {
  language: Language;
  yours: YourServer[];
  review: string | null;
  read: ReadProviders;
  onAdd: (purpose: Purpose) => void;
  onEdit: (id: string, purpose: Purpose) => void;
}) {
  const service = useService(ILanguageServersService);
  const choosing = useWork();
  const [isInstallOpen, setInstallOpen] = useState(false);
  const choose = (server: string | null) =>
    choosing.start(() => service.choose(language.id, server, review), server ?? "");
  const shown = choosing.isWorking ? choosing.of || null : language.chosen;
  const reset =
    language.chosen && language.nitsChoice !== null ? (
      <Button size="sm" tone="ghost" onClick={() => choose(null)}>
        <Undo width={14} height={14} />
        Back to nit's choice
      </Button>
    ) : null;
  const server = language.answering;
  return (
    <Section title="Server" about="Answers definitions, hover and callers" action={reset}>
      {server ? (
        <Lines>
          <ServerLine
            server={server}
            icon={<LanguageIcon id={language.id} size={18} />}
            title={
              <span className="flex min-w-0 flex-col">
                <span className="truncate text-body font-medium text-ink">
                  {chosenName(language, yours) ?? server.name}
                </span>
                {server.program ? (
                  <span className="truncate font-mono text-caption text-ink-3">
                    {[server.program, server.version].filter(Boolean).join(" ")}
                  </span>
                ) : (
                  <span className="truncate text-caption text-ink-3">Answers for these files now</span>
                )}
              </span>
            }
            isHere
            isOpen={isInstallOpen}
            onOpen={setInstallOpen}
            read={read}
            review={review}
          />
        </Lines>
      ) : language.problem ? (
        <div data-row role="alert" className="flex items-center gap-3 rounded-card bg-surface px-3 py-2.5">
          <p className="flex-1 text-caption text-pretty text-red-ink">
            {language.problem} Until it runs, nit's own reading answers.
          </p>
          {reset}
        </div>
      ) : null}
      {language.nitsChoice === null ? null : (
        <fieldset className="mt-3 min-w-0">
          <legend className="sr-only">Server for {nameOf(language)}</legend>
          <div className="divide-y divide-line-soft rounded-card bg-surface px-1 inset-ring inset-ring-line-soft">
            {choicesOf(language, yours).map((c) => (
              <ChoiceRow
                key={c.id ?? ""}
                choice={c}
                language={language.id}
                isChosen={c.id === shown}
                isBusy={choosing.isWorking}
                review={review}
                onChoose={() => choose(c.id)}
                onEdit={() => c.yours && onEdit(c.yours.id, "server")}
              />
            ))}
            <div data-row className="px-2 py-1.5">
              <Button size="sm" tone="ghost" onClick={() => onAdd("server")}>
                <Plus width={14} height={14} />
                Add your own…
              </Button>
            </div>
          </div>
          {choosing.error ? (
            <p role="alert" className="mt-1.5 text-caption text-pretty text-red-ink">
              {reasonOf(choosing.error)}
            </p>
          ) : null}
        </fieldset>
      )}
    </Section>
  );
}

/** One server the language can have: a round mark on the one chosen, and Edit and Remove for yours. */
function ChoiceRow({
  choice: c,
  language,
  isChosen,
  isBusy,
  review,
  onChoose,
  onEdit,
}: {
  choice: ServerChoice;
  language: string;
  isChosen: boolean;
  isBusy: boolean;
  review: string | null;
  onChoose: () => void;
  onEdit: () => void;
}) {
  const about = `${language}-${c.id ?? "nit"}-about`;
  return (
    <div data-row className="flex min-h-11 items-center gap-2 px-2 py-1.5">
      <label className="group flex min-w-0 flex-1 cursor-pointer items-center gap-2.5 has-disabled:cursor-default">
        <input
          type="radio"
          name={`${language}-server`}
          aria-label={c.name}
          aria-describedby={about}
          checked={isChosen}
          disabled={isBusy}
          onChange={onChoose}
          className="peer sr-only"
        />
        <span className="flex size-3.5 shrink-0 items-center justify-center rounded-full ring ring-line-strong group-has-checked:bg-accent-solid group-has-checked:ring-accent-solid peer-focus-visible:shadow-focus-field">
          <span className="size-1.5 rounded-full bg-on-accent opacity-0 group-has-checked:opacity-100" />
        </span>
        <span className="flex min-w-0 flex-col">
          <span className="truncate text-body text-ink">{c.name}</span>
          <span id={about} className={`text-caption text-pretty ${c.problem ? "text-red-ink" : "text-ink-3"}`}>
            {c.problem ?? c.about}
          </span>
        </span>
      </label>
      {c.yours ? <YoursActions server={c.yours} review={review} onEdit={onEdit} /> : null}
    </div>
  );
}

/** Edit and Remove, for a server of yours. Remove asks first: it takes it out of config.toml. */
function YoursActions({ server, review, onEdit }: { server: YourServer; review: string | null; onEdit: () => void }) {
  const service = useService(ILanguageServersService);
  const removing = useConfirm({ isBrief: true });
  const [error, setError] = useState<string | null>(null);
  return (
    <span className="flex shrink-0 items-center gap-1">
      {error ? <span className="max-w-60 truncate text-caption text-red-ink">{error}</span> : null}
      <IconButton label={`Edit ${server.name}`} side="top" onClick={onEdit}>
        <EditPencil width={16} height={16} />
      </IconButton>
      <Button
        size="sm"
        tone={removing.isAsking ? "secondary" : "ghost"}
        className={removing.isAsking ? "text-red-ink" : ""}
        onClick={() =>
          removing.press(async () => {
            setError(null);
            await service.remove(server.id, review).catch((e) => setError(reasonOf(e)));
          })
        }
        onBlur={removing.leave}
      >
        <Trash width={14} height={14} />
        {removing.isAsking ? `Remove ${server.name}?` : "Remove"}
      </Button>
    </span>
  );
}

/** Your servers that check the language's files beside its server. */
function LintersSection({
  language,
  yours,
  review,
  read,
  isPicking,
  onPick,
  onCancel,
  onAdd,
  onEdit,
}: {
  language: Language;
  yours: YourServer[];
  review: string | null;
  read: ReadProviders;
  isPicking: boolean;
  onPick: () => void;
  onCancel: () => void;
  onAdd: (purpose: Purpose) => void;
  onEdit: (id: string, purpose: Purpose) => void;
}) {
  const action = isPicking ? null : (
    <Button size="sm" tone="ghost" onClick={onPick}>
      <Plus width={14} height={14} />
      Add a linter
    </Button>
  );
  return (
    <Section title="Linters" about="Their problems show beside the server's" action={action}>
      <Lines>
        {language.linters.map((l) => (
          <LinterLine
            key={l.id}
            linter={l}
            server={yours.find((s) => s.id === l.id) ?? null}
            language={language}
            review={review}
            read={read}
            onEdit={() => onEdit(l.id, "linter")}
          />
        ))}
        {!language.linters.length && !isPicking ? (
          <div data-row>
            <EmptyLine>No linters. Add one of yours, like oxc.</EmptyLine>
          </div>
        ) : null}
      </Lines>
      {isPicking ? (
        <LinterPicker language={language} yours={yours} review={review} onCancel={onCancel} onAdd={onAdd} />
      ) : null}
    </Section>
  );
}

/** One linter: its state and switch, Edit, and Remove from this language (it stays yours). */
function LinterLine({
  linter,
  server,
  language,
  review,
  read,
  onEdit,
}: {
  linter: Linter;
  server: YourServer | null;
  language: Language;
  review: string | null;
  read: ReadProviders;
  onEdit: () => void;
}) {
  const service = useService(ILanguageServersService);
  const removing = useWork();
  const [isInstallOpen, setInstallOpen] = useState(false);
  const name = server?.name ?? linter.id;
  const actions = (
    <>
      <IconButton label={`Edit ${name}`} side="top" onClick={onEdit}>
        <EditPencil width={16} height={16} />
      </IconButton>
      <IconButton
        label={`Remove ${name} from ${nameOf(language)}`}
        side="top"
        loading={removing.isSlow}
        onClick={() => removing.start(() => service.lint(language.id, linter.id, false, review))}
      >
        <Xmark width={16} height={16} />
      </IconButton>
    </>
  );
  const title = (
    <span className="flex min-w-0 flex-col">
      <span className="truncate text-body font-medium text-ink">{name}</span>
      <span className="truncate font-mono text-caption text-ink-3">{server ? commandLine(server.command) : ""}</span>
    </span>
  );
  const failed = removing.error ? (
    <p role="alert" className="-mt-1 pb-2 pl-8 text-caption text-red-ink">
      {reasonOf(removing.error)}
    </p>
  ) : null;
  if (linter.server)
    return (
      <div>
        <ServerLine
          server={linter.server}
          icon={<LanguageIcon id="" size={16} />}
          title={title}
          after={actions}
          isHere={false}
          isOpen={isInstallOpen}
          onOpen={setInstallOpen}
          read={read}
          review={review}
        />
        {failed}
      </div>
    );
  return (
    <div data-row className="px-2">
      <div className="flex min-h-11 items-center gap-3 py-1">
        <span className="flex w-5 shrink-0 justify-center">
          <LanguageIcon id="" size={16} />
        </span>
        {title}
        <span className="ml-auto flex shrink-0 items-center gap-1">{actions}</span>
      </div>
      {linter.problem ? (
        <p className="-mt-1 pb-2 pl-8 text-caption text-pretty text-red-ink">{linter.problem}</p>
      ) : null}
      {failed}
    </div>
  );
}

/** Picks one of your servers to lint the language's files, or starts a new one. */
function LinterPicker({
  language,
  yours,
  review,
  onCancel,
  onAdd,
}: {
  language: Language;
  yours: YourServer[];
  review: string | null;
  onCancel: () => void;
  onAdd: (purpose: Purpose) => void;
}) {
  const service = useService(ILanguageServersService);
  const adding = useWork();
  const choices = linterChoicesOf(language, yours);
  const add = (id: string) =>
    adding.start(async () => {
      await service.lint(language.id, id, true, review);
      onCancel();
    }, id);
  return (
    <div data-row className="mt-3 rounded-card bg-surface p-3 inset-ring inset-ring-line-soft">
      <p className="text-caption text-ink-2">
        {choices.length
          ? `Your servers that read ${nameOf(language)} files:`
          : `None of your servers reads ${nameOf(language)} files yet.`}
      </p>
      {choices.length ? (
        <ul className="mt-1.5 flex flex-col">
          {choices.map((s) => (
            <li key={s.id} className="flex items-center gap-2 py-1">
              <span className="min-w-0 flex-1">
                <span className="text-body text-ink">{s.name}</span>{" "}
                <span className="font-mono text-caption text-ink-3">{commandLine(s.command)}</span>
              </span>
              <Button size="sm" loading={adding.isSlow && adding.of === s.id} onClick={() => add(s.id)}>
                Add {s.name}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
      {adding.error ? (
        <p role="alert" className="mt-1.5 text-caption text-pretty text-red-ink">
          {reasonOf(adding.error)}
        </p>
      ) : null}
      <Footer>
        <Button size="sm" tone="ghost" onClick={() => onAdd("linter")}>
          <Plus width={14} height={14} />
          Add your own…
        </Button>
        <Button size="sm" onClick={onCancel}>
          Cancel
        </Button>
      </Footer>
    </div>
  );
}

const Footer = ({ children }: { children: ReactNode }) => (
  <div className="mt-2 flex items-center justify-end gap-2">{children}</div>
);
