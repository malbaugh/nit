/** When a commit was made, as short as it can be said: the time today, the day before that, and the year when it isn't this one. */
export function commitWhen(at: number, now = Date.now()): string {
  const then = new Date(at);
  const today = new Date(now);
  if (then.toDateString() === today.toDateString())
    return then.toLocaleTimeString("en", { hour: "2-digit", minute: "2-digit", hour12: false });
  const year = then.getFullYear() === today.getFullYear() ? undefined : "2-digit";
  return then.toLocaleDateString("en", { day: "numeric", month: "short", year });
}
