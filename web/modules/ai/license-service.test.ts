import { afterEach, expect, jest, spyOn, test } from "bun:test";
import { environmentManager, QueryClient } from "@tanstack/react-query";
import { noop } from "~/shared/lib/lifecycle";
import { wait } from "~/shared/lib/test-clock";
import { api, licenseQuery } from "~/shared/server/api";
import type { LicenseStatus } from "~/shared/server/nit";
import { Store } from "~/shared/state/service";
import { LicenseService, type LicenseSlice, putLicense } from "./license-service";

const COMMUNITY = { edition: { edition: "community", locked: "no-key" } } as LicenseStatus;
const PRO = { edition: { edition: "pro", reason: "local" } } as LicenseStatus;
const WAITING = { ...COMMUNITY, keychainWaiting: true };

// With no window it takes this for a server, where nothing is asked again on its own.
environmentManager.setIsServer(() => false);

const ask = spyOn(api, "license");
const open: LicenseService[] = [];
afterEach(() => {
  for (const service of open.splice(0)) service.dispose();
  ask.mockReset();
  jest.useRealTimers();
});

/** Lets what the last answer started settle, on a clock of the test's or the real one. */
const settled = () => new Promise((resolve) => setImmediate(resolve));

/** A page opened while the server gives `answers`, the last of them from then on. */
async function opened(...answers: (LicenseStatus | Error)[]) {
  ask.mockImplementation(async () => {
    const answer = answers.length > 1 ? answers.shift() : answers[0];
    if (answer instanceof Error) throw answer;
    return answer as LicenseStatus;
  });
  const queries = new QueryClient();
  const store = new Store<LicenseSlice>({ settingsOpen: false, settingsPage: "appearance" });
  const said: string[] = [];
  const license = new LicenseService(store, queries, (m) => said.push(m));
  open.push(license);
  await settled();
  return { license, store, said, known: () => queries.getQueryData(licenseQuery.queryKey)?.edition.edition };
}

test("Community locks AI features once the server says so, and Pro opens at its section", async () => {
  const { license, store } = await opened(COMMUNITY);
  expect(license.isAiLocked).toBe(true);
  license.openProSettings();
  expect(store.get()).toMatchObject({ settingsOpen: true, settingsPage: "pro" });
});

test("while the keychain waits nothing shows as locked, it is said once, and it is asked until answered", async () => {
  jest.useFakeTimers();
  const { license, said, known } = await opened(WAITING, WAITING, PRO);
  expect(known()).toBeUndefined();
  expect(license.isAiLocked).toBe(false);
  await license.loadLicense();
  expect(said).toHaveLength(1);
  await wait(2_000);
  expect(known()).toBe("pro");
  expect(said).toHaveLength(1);
  // Known now: not asked for again.
  expect(ask).toHaveBeenCalledTimes(3);
});

test("an edition already known stays when the keychain waits later, as nit restarts", async () => {
  const { license, known } = await opened(COMMUNITY, WAITING);
  await license.loadLicense();
  expect(known()).toBe("community");
  expect(license.isAiLocked).toBe(true);
});

test("Check again asks Dodo now, and what it says takes over", async () => {
  const { license, known } = await opened(COMMUNITY, PRO);
  await license.loadLicense(true);
  expect(ask).toHaveBeenLastCalledWith(true);
  expect(known()).toBe("pro");
});

test("Check again that can't reach nit throws for the press to say so; loading the page stays quiet", async () => {
  const { license, known, said } = await opened(new Error("Dodo Payments couldn't be reached."));
  await license.loadLicense();
  await expect(license.loadLicense(true)).rejects.toThrow("Dodo Payments couldn't be reached.");
  expect(known()).toBeUndefined();
  expect(said).toEqual([]);
});

test("Check again while the keychain waits throws why", async () => {
  const { license, known } = await opened(WAITING);
  await expect(license.loadLicense(true)).rejects.toThrow("Answer your system's keychain prompt first.");
  expect(known()).toBeUndefined();
});

test("a read that was on its way when the key was activated doesn't take Pro away again", async () => {
  const queries = new QueryClient();
  const slow = Promise.withResolvers<LicenseStatus>();
  ask.mockImplementation(() => slow.promise);
  const reading = queries.query(licenseQuery).catch(noop);
  await putLicense(queries, PRO);
  slow.resolve(COMMUNITY);
  await reading;
  expect(queries.getQueryData(licenseQuery.queryKey)).toEqual(PRO);
});
