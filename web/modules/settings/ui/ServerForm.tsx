import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { type ReactNode, useId, useState } from "react";
import type { ServerSaving } from "~/shared/server/api";
import type { Language } from "~/shared/server/nit";
import { serverCheckQuery } from "~/shared/server/query";
import { Button, IconButton } from "~/ui/Button";
import { ArrowRight, Plus, WarningTriangle, Xmark } from "~/ui/icons";
import { Disclosure } from "~/ui/marks";
import type { Purpose } from "../language-drawer-machine";
import { entryOf, type FileType, type ServerForm as Form } from "../language-servers-service";
import { FIELD } from "./controls/fields";

/**
 * A server of yours, written or changed: its name, the command that runs it, the files it reads
 * and what it is started with. What nit would say of it shows as you type, before it is saved.
 * Save and Cancel stay in view at the bottom.
 */
export function ServerForm({
  language,
  initial,
  was,
  purpose,
  error,
  isSaving,
  review,
  onSave,
  onCancel,
}: {
  /** The language it is added for; null when one of yours is changed. */
  language: Language | null;
  initial: Form;
  was: string | null;
  purpose: Purpose;
  /** Why the last save didn't happen. */
  error: string | null;
  isSaving: boolean;
  review: string | null;
  onSave: (saving: ServerSaving) => void;
  onCancel: () => void;
}) {
  const [form, setForm] = useState(initial);
  // Nothing is said of what you haven't typed yet.
  const [isTouched, setTouched] = useState(false);
  const [isOptionsOpen, setOptionsOpen] = useState(initial.options !== "");
  const ids = useId();
  const entry = entryOf(form);
  const check = useQuery({
    ...serverCheckQuery(entry, was, review),
    enabled: isTouched,
    placeholderData: keepPreviousData,
  });
  const problem = error ?? (isTouched ? (check.data?.problem ?? null) : null);
  const edit = (change: Partial<Form>) => {
    setForm({ ...form, ...change });
    setTouched(true);
  };
  const setFile = (i: number, change: Partial<FileType>) =>
    edit({ files: form.files.map((f, j) => (j === i ? { ...f, ...change } : f)) });
  const save = () => {
    setTouched(true);
    onSave({
      entry,
      was,
      language: was ? null : (language?.id ?? null),
      role: was || !language ? null : purpose,
    });
  };
  const heading = was ? `Edit ${was}` : purpose === "linter" ? "Add a linter" : "Add your own server";
  // What each field takes, by example: a language nit has none for gets one of those.
  const example =
    purpose === "linter"
      ? { name: "oxc", command: "oxc_language_server", ext: "ts", id: "typescript" }
      : language || was
        ? { name: "tsgo", command: "tsgo --lsp", ext: "ts", id: "typescript" }
        : { name: "nil", command: "nil", ext: "nix", id: "nix" };

  return (
    <form
      data-row
      aria-label={heading}
      className="mt-6"
      onSubmit={(e) => {
        e.preventDefault();
        save();
      }}
    >
      <h3 className="text-body font-medium text-ink">{heading}</h3>
      <p className="mt-0.5 text-caption text-pretty text-ink-3">
        {purpose === "linter"
          ? "Its problems show beside the server's. It answers nothing else."
          : "It answers definitions, hover and callers for the files below."}
      </p>
      <div className="mt-4 flex flex-col gap-4">
        <Field id={`${ids}-name`} label="Name" hint="How config.toml and this page name it.">
          <input
            id={`${ids}-name`}
            value={form.name}
            onChange={(e) => edit({ name: e.target.value })}
            placeholder={example.name}
            spellCheck={false}
            autoComplete="off"
            className={`${FIELD} w-64`}
          />
        </Field>
        <Field
          id={`${ids}-command`}
          label="Command"
          hint="The program and its arguments. It talks LSP over stdin and stdout."
        >
          <input
            id={`${ids}-command`}
            value={form.command}
            onChange={(e) => edit({ command: e.target.value })}
            placeholder={example.command}
            spellCheck={false}
            autoComplete="off"
            className={`${FIELD} w-full font-mono text-caption`}
          />
        </Field>
        <fieldset className="flex min-w-0 flex-col gap-1.5">
          <legend className="text-caption font-medium text-ink-2">File types</legend>
          <p className="-mt-1 text-caption text-ink-3">Each extension, and the language id the server is told.</p>
          {form.files.map((f, i) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: rows have no id of their own, and one is typed in
            <div key={i} className="flex items-center gap-2">
              <input
                aria-label={`Extension ${i + 1}`}
                value={f.ext}
                onChange={(e) => setFile(i, { ext: e.target.value })}
                placeholder={example.ext}
                spellCheck={false}
                className={`${FIELD} w-24 font-mono text-caption`}
              />
              <ArrowRight aria-hidden width={14} height={14} className="shrink-0 text-ink-3" />
              <input
                aria-label={`Language id for ${f.ext ? `.${f.ext.replace(/^\./, "")}` : `extension ${i + 1}`}`}
                value={f.languageId}
                onChange={(e) => setFile(i, { languageId: e.target.value })}
                placeholder={example.id}
                spellCheck={false}
                className={`${FIELD} w-48 font-mono text-caption`}
              />
              <IconButton
                label={`Remove ${f.ext ? `.${f.ext.replace(/^\./, "")}` : "this file type"}`}
                size="sm"
                side="top"
                onClick={() => edit({ files: form.files.filter((_, j) => j !== i) })}
              >
                <Xmark width={14} height={14} />
              </IconButton>
            </div>
          ))}
          <div>
            <Button
              size="sm"
              tone="ghost"
              onClick={() => edit({ files: [...form.files, { ext: "", languageId: "" }] })}
            >
              <Plus width={14} height={14} />
              Add a file type
            </Button>
          </div>
        </fieldset>
        <div>
          <button
            type="button"
            aria-expanded={isOptionsOpen}
            onClick={() => setOptionsOpen(!isOptionsOpen)}
            className="flex items-center gap-1 rounded-chip text-caption font-medium text-ink-2 outline-none hover:text-ink focus-visible:shadow-focus-field"
          >
            <Disclosure open={isOptionsOpen} />
            Initialization options
            <span className="font-normal text-ink-3">optional</span>
          </button>
          {isOptionsOpen ? (
            <textarea
              aria-label="Initialization options, as JSON"
              value={form.options}
              onChange={(e) => edit({ options: e.target.value })}
              placeholder='{ "preferences": {} }'
              spellCheck={false}
              rows={4}
              className={`${FIELD} mt-1.5 h-auto w-full py-1.5 font-mono text-caption`}
            />
          ) : null}
        </div>
        <p className="flex gap-1.5 text-caption text-pretty text-ink-3">
          <WarningTriangle aria-hidden width={14} height={14} className="mt-px shrink-0 text-orange" />
          nit runs it as you, in the repository, once you turn it on there. An agent never starts it.
        </p>
      </div>
      <div className="sticky bottom-0 z-10 -mx-5 mt-6 flex items-center gap-3 border-t border-line-soft bg-canvas px-5 py-3">
        <p role="alert" className="min-w-0 flex-1 text-caption text-pretty text-red-ink">
          {problem}
        </p>
        <Button onClick={onCancel}>Cancel</Button>
        <Button
          tone="primary"
          loading={isSaving}
          disabled={isTouched && problem !== null && error === null}
          explained
          onClick={save}
        >
          Save
        </Button>
      </div>
    </form>
  );
}

/** One field: its label, the input, and a line on what goes in it. */
function Field({ id, label, hint, children }: { id: string; label: string; hint: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-caption font-medium text-ink-2">
        {label}
      </label>
      {children}
      <p className="text-caption text-ink-3">{hint}</p>
    </div>
  );
}
