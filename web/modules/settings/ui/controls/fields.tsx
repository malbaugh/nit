import { Toggle } from "@base-ui/react/toggle";
import { ToggleGroup } from "@base-ui/react/toggle-group";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { Option } from "~/ui/Select";

export const FIELD =
  "h-7 min-w-0 rounded-control bg-field px-2.5 text-body text-ink inset-ring inset-ring-line outline-none placeholder:text-ink-3 focus:bg-transparent focus:shadow-focus-field";

/** One of two or three choices, side by side: one click, and every choice in view. */
export function Segmented<T extends string>({
  value,
  options,
  onChange,
  label,
}: {
  value: T;
  options: readonly Option[];
  onChange: (v: T) => void;
  label: string;
}) {
  return (
    <ToggleGroup
      aria-label={label}
      value={[value]}
      onValueChange={(v) => {
        if (v[0]) onChange(v[0] as T);
      }}
      className="flex h-7 w-fit items-center gap-px rounded-control bg-field p-0.5 inset-ring inset-ring-line"
    >
      {options.map((o) => (
        <Toggle
          key={o.value}
          value={o.value}
          className="h-6 rounded-chip px-2.5 text-caption font-medium whitespace-nowrap text-ink-3 hover:text-ink data-pressed:bg-overlay data-pressed:text-ink data-pressed:shadow-raised"
        >
          {o.label}
        </Toggle>
      ))}
    </ToggleGroup>
  );
}

export function Stepper(o: {
  label: string;
  value: number;
  onChange: (v: number) => void;
  min: number;
  max: number;
  step: number;
  unit: string;
}) {
  const btn = `flex size-6 items-center justify-center rounded-chip text-reading text-ink-2 active:scale-97 hover:bg-hover hover:text-ink`;
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset draws its own border and legend
    <div
      role="group"
      aria-label={o.label}
      className="flex h-7 w-fit items-center rounded-control bg-field p-0.5 inset-ring inset-ring-line"
    >
      <button
        type="button"
        aria-label="Smaller"
        className={btn}
        disabled={o.value <= o.min}
        onClick={() => o.onChange(Math.max(o.min, o.value - o.step))}
      >
        −
      </button>
      <output className="w-[52px] text-center text-body font-medium text-ink tabular-nums">
        {o.value}
        <span className="text-ink-3"> {o.unit}</span>
      </output>
      <button
        type="button"
        aria-label="Larger"
        className={btn}
        disabled={o.value >= o.max}
        onClick={() => o.onChange(Math.min(o.max, o.value + o.step))}
      >
        +
      </button>
    </div>
  );
}

/**
 * A short text setting, saved when you leave the field or press Enter, or when Settings closes
 * with it still being typed (Esc, ⌘,): closing doesn't blur it.
 */
export function TextField(o: {
  label: string;
  value: string;
  placeholder: string;
  onSave: (v: string) => void;
  width?: string;
  mono?: boolean;
  disabled?: boolean;
}) {
  const [text, setText] = useState(o.value);
  // A new value from the server replaces what is typed.
  const [shown, setShown] = useState(o.value);
  if (o.value !== shown) {
    setShown(o.value);
    setText(o.value);
  }
  const latest = useRef({ text, value: o.value, onSave: o.onSave });
  useLayoutEffect(() => {
    latest.current = { text, value: o.value, onSave: o.onSave };
  });
  /** What was last sent, so a refusal's remount doesn't send it again. */
  const sent = useRef<string | null>(null);
  // One function for the field's whole life: it saves on blur, and once more as the field goes.
  const [save] = useState(() => () => {
    const { text, value, onSave } = latest.current;
    const typed = text.trim();
    if (typed === value || typed === sent.current) return;
    sent.current = typed;
    onSave(typed);
  });
  useEffect(() => save, [save]);
  return (
    <input
      value={text}
      disabled={o.disabled}
      onChange={(e) => {
        setText(e.target.value);
        sent.current = null;
      }}
      onBlur={save}
      onKeyDown={(e) => e.key === "Enter" && e.currentTarget.blur()}
      placeholder={o.placeholder}
      spellCheck={false}
      autoComplete="off"
      aria-label={o.label}
      className={`${FIELD} ${o.width ?? "w-full"} ${o.mono ? "font-mono text-caption" : ""}`}
    />
  );
}
