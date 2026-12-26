import type { InputHTMLAttributes, ReactNode, Ref } from "react";

/** A one-line text field: an icon before the text, a key or a button after it. */
export function Field({
  icon,
  trailing,
  className = "",
  ref,
  ...props
}: InputHTMLAttributes<HTMLInputElement> & { icon?: ReactNode; trailing?: ReactNode; ref?: Ref<HTMLInputElement> }) {
  return (
    <label
      className={`flex h-7 items-center gap-1.5 rounded-control bg-field px-2 text-ink-3 hover:bg-hover focus-within:bg-transparent focus-within:text-ink focus-within:shadow-focus-field ${className}`}
    >
      {icon}
      <input
        ref={ref}
        className="h-full min-w-0 flex-1 bg-transparent text-body text-ink outline-none placeholder:text-ink-3"
        {...props}
      />
      {trailing}
    </label>
  );
}

/** On or off. Disabled, it shows its value faded and doesn't change. */
export function Switch({
  on,
  onChange,
  label,
  disabled = false,
}: {
  on: boolean;
  onChange: (on: boolean) => void;
  label: string;
  disabled?: boolean;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={label}
      disabled={disabled}
      onClick={() => onChange(!on)}
      className="group relative h-4.5 w-7.5 shrink-0 rounded-full bg-line-strong transition duration-150 ease-in-out aria-checked:bg-accent-solid disabled:opacity-45"
    >
      <span className="absolute top-0.5 left-0.5 size-3.5 rounded-full bg-white shadow-sm transition duration-150 ease-in-out group-aria-checked:translate-x-3" />
    </button>
  );
}

/**
 * One choice of a few: in one row, a round mark on the
 * one picked. Native radios underneath, so the arrow keys move between them.
 */
export function Choices<T extends string>({
  name,
  label,
  value,
  onChange,
  options,
}: {
  name: string;
  /** What the choice decides, for a screen reader. */
  label: string;
  value: T;
  onChange: (value: T) => void;
  /** A disabled option shows, faded, and can't be picked: say why beside the choices. */
  options: { value: T; label: ReactNode; disabled?: boolean }[];
}) {
  return (
    <fieldset className="flex flex-wrap items-center gap-x-4">
      <legend className="sr-only">{label}</legend>
      {options.map((o) => (
        <label
          key={o.value}
          className="group flex -mx-1.5 h-6 cursor-pointer items-center gap-1.5 rounded-chip px-1.5 text-caption text-ink-2 hover:text-ink has-checked:text-ink has-disabled:cursor-default has-disabled:opacity-45 has-disabled:hover:text-ink-2 has-focus-visible:shadow-focus-field"
        >
          <input
            type="radio"
            name={name}
            value={o.value}
            checked={o.value === value}
            disabled={o.disabled}
            onChange={() => onChange(o.value)}
            className="sr-only"
          />
          <span className="flex size-3.5 shrink-0 items-center justify-center rounded-full ring ring-line-strong group-has-checked:bg-accent-solid group-has-checked:ring-accent-solid">
            <span className="size-1.5 rounded-full bg-on-accent opacity-0 group-has-checked:opacity-100" />
          </span>
          {o.label}
        </label>
      ))}
    </fieldset>
  );
}
