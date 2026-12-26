import { useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { reasonOf } from "~/shared/server/answers";
import { api, type ConfigSetting } from "~/shared/server/api";
import { configQuery, queryClient } from "~/shared/server/query";
import { INotificationService } from "~/shared/services/notification-service";
import { useService, useServices } from "~/shared/state/service";
import { useStore } from "~/shared/state/state";
import { Switch } from "~/ui/Field";
import { Select } from "~/ui/Select";
import type { Def, Value } from "../../settings-defs";
import { useSwitchNotSaved } from "../pages/ai/Learned";
import { Segmented, Stepper, TextField } from "./fields";
import { Row } from "./layout";

/** A setting drawn from its definition. */
export function Setting({ def, example, before }: { def: Def; example?: ReactNode; before?: ReactNode }) {
  const services = useServices();
  const value = useStore(def.get);
  // Changed and reset follow the file when the server lists it: changed is what the file says
  // (or the value just set here, before the file is read again), and reset takes the key out.
  const entry = useEntry(def.configKey);
  const notifications = useService(INotificationService);
  const reset = async () => {
    if (!entry || !def.configKey) return def.set(def.default, services);
    try {
      await resetKey(def.configKey);
      // The default applies here through the definition, whatever kind it is: the server's push
      // carries preferences and the theme only, and a default it is sent isn't written to the file.
      def.set(def.default, services);
    } catch (e) {
      notifications.error(`Couldn't reset ${def.label}`, { why: reasonOf(e), again: () => void reset() });
    }
  };
  return (
    <Row
      label={def.label}
      doc={def.doc}
      more={def.more}
      example={example}
      keys={def.keys}
      configKey={def.configKey}
      error={entry?.error}
      find={def.find}
      changed={value !== def.default || !!entry?.changed}
      onReset={() => void reset()}
    >
      {before}
      <Control def={def} value={value} />
    </Row>
  );
}

function Control({ def, value }: { def: Def; value: Value }) {
  const services = useServices();
  const set = (v: Value) => def.set(v, services);
  const c = def.control;
  if (c.type === "segmented")
    return <Segmented label={def.label} value={String(value)} options={c.options} onChange={set} />;
  if (c.type === "select") {
    // A value written in the file by hand that the list doesn't offer is listed too, as it is.
    const options = c.options.some((o) => o.value === String(value))
      ? c.options
      : [...c.options, { value: String(value), label: def.say?.(value) ?? String(value) }];
    return <Select label={def.label} value={String(value)} options={options} onChange={set} />;
  }
  if (c.type === "switch") return <Switch label={def.label} on={value === true} onChange={set} />;
  if (c.type === "stepper") return <Stepper label={def.label} value={Number(value)} {...c} onChange={set} />;
  return (
    <TextField label={def.label} value={String(value)} placeholder={c.placeholder} onSave={set} width="w-[180px]" />
  );
}

/**
 * `~/.config/nit/config.toml` as the server lists it for Settings: the file, what is wrong in it,
 * and every setting by its key with its default, whether it is changed, and its own problem
 * (crates/nit/src/app/conf.rs `listing`). A nit without the route answers nothing, and Settings
 * then compares with the page's own defaults.
 */
export function useConfig() {
  return useQuery(configQuery).data;
}

/** One setting's entry, by its key in the file. */
export function useEntry(key: string | undefined): ConfigSetting | undefined {
  const config = useConfig();
  return key ? config?.entries.find((e) => e.key === key) : undefined;
}

/** The file changed (a setting was saved, or reset): ask again. */
export const refreshConfig = () => void queryClient.invalidateQueries({ queryKey: configQuery.queryKey });

/** Takes a setting's key out of the file, so its default applies; the server sends the page the new value. */
export async function resetKey(key: string) {
  const entry = await api.setConfig(key, null);
  queryClient.setQueryData(configQuery.queryKey, (c) =>
    c ? { ...c, entries: c.entries.map((e) => (e.key === key ? { ...e, ...entry } : e)) } : c,
  );
}

/** A config value that is on when it is `true`. */
const isTrue = (v: unknown) => v === true;

/**
 * A switch for a setting of config.toml alone (no preference behind it): it moves at once, and a
 * failure, or the file's answer, puts it where the file has it. `on` reads the file's value.
 */
export function ConfigSwitch({
  configKey,
  label,
  doc,
  more,
  find,
  on = isTrue,
  after,
  disabled = false,
}: {
  configKey: string;
  label: string;
  doc: string;
  more?: string;
  find?: string;
  on?: (value: unknown) => boolean;
  /** What else changes with it, once it is saved. */
  after?: () => void;
  /** Shown, but not to be changed now (what it depends on is off). */
  disabled?: boolean;
}) {
  const entry = useEntry(configKey);
  const [flipped, setFlipped] = useState<boolean>();
  const notSaved = useSwitchNotSaved();
  if (!entry) return null;
  const set = async (value: boolean) => {
    setFlipped(value);
    try {
      await api.setConfig(configKey, value);
    } catch (e) {
      notSaved(label, value, e, () => void set(value));
    }
    refreshConfig();
    after?.();
    setFlipped(undefined);
  };
  return (
    <Row label={label} doc={doc} more={more} configKey={configKey} find={find}>
      <Switch on={flipped ?? on(entry.value)} onChange={(v) => void set(v)} label={label} disabled={disabled} />
    </Row>
  );
}
