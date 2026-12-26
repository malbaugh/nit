import {
  DateFormatter,
  fromAbsolute,
  getLocalTimeZone,
  isSameDay,
  isSameYear,
  parseAbsolute,
} from "@internationalized/date";

/** Dates and times of day, as nit reads and says them. Moments are kept as milliseconds since 1970. */

/** Your own language, for what is said as your computer says it. */
const LOCALE = new Intl.DateTimeFormat().resolvedOptions().locale;

const here = (ms: number) => fromAbsolute(ms, getLocalTimeZone());
const said = (locale: string, options: Intl.DateTimeFormatOptions) => {
  const format = new DateFormatter(locale, options);
  return (ms: number) => format.format(here(ms).toDate());
};

/** The moment an ISO time from GitHub or another host names, whatever its offset. */
export const msOf = (iso: string) => parseAbsolute(iso, "UTC").toDate().getTime();

/** A moment for a machine to read: `2026-12-25T10:00:00.000Z`. */
export const isoOf = (ms: number) => fromAbsolute(ms, "UTC").toAbsoluteString();

/** Dec 25, 2026, 10:05 AM */
export const dayAndTime = said("en", { dateStyle: "medium", timeStyle: "short" });
/** 25 Dec 2026, in your own order. */
export const dayOf = said(LOCALE, { day: "numeric", month: "short", year: "numeric" });
/** 25/12/2026, in your own order. */
export const shortDayOf = said(LOCALE, {});
/** A time of day to the minute: when something may be tried again. */
export const timeOfDay = said(LOCALE, { hour: "numeric", minute: "2-digit" });
/** A time of day to the second: a check made twice in a minute reads as two. */
export const clockOf = said(LOCALE, { hour: "numeric", minute: "2-digit", second: "2-digit" });

const time = said("en", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const dayThisYear = said("en", { day: "numeric", month: "short" });
const dayBefore = said("en", { day: "numeric", month: "short", year: "2-digit" });

/** A moment as short as it can be said: the time today, the day before that, and the year when it isn't this one. */
export function shortWhen(ms: number, now = Date.now()): string {
  const [then, today] = [here(ms), here(now)];
  if (isSameDay(then, today)) return time(ms);
  return isSameYear(then, today) ? dayThisYear(ms) : dayBefore(ms);
}

const relative = new Intl.RelativeTimeFormat(undefined, { numeric: "auto", style: "narrow" });

/** How long ago, as a sentence says it: "just now", "4m ago", "2h ago", "3d ago". */
export function ago(ms: number) {
  const s = Math.round((ms - Date.now()) / 1000);
  if (s > -45) return "just now";
  if (s > -3600) return relative.format(Math.round(s / 60), "minute");
  if (s > -86400) return relative.format(Math.round(s / 3600), "hour");
  return relative.format(Math.round(s / 86400), "day");
}

/** How long ago, where a column has room for a few characters: "now", "4m", "2h", "3d". */
export function shortAgo(ms: number) {
  const m = Math.round((Date.now() - ms) / 60_000);
  if (m < 1) return "now";
  if (m < 60) return `${m}m`;
  if (m < 1440) return `${Math.round(m / 60)}h`;
  return `${Math.round(m / 1440)}d`;
}
