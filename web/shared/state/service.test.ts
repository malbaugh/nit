import { expect, test } from "bun:test";
import { toDisposable } from "../lib/lifecycle";
import { createServiceId, ServiceCollection, Store } from "./service";

test("a collection gives back what was set, says when one is missing, and disposes newest first", () => {
  const first = createServiceId<{ name: string }>("first");
  const second = createServiceId<{ name: string }>("second");
  const services = new ServiceCollection();
  const disposed: string[] = [];
  services.set(first, { name: "a", ...toDisposable(() => disposed.push("a")) });
  services.set(second, { name: "b", ...toDisposable(() => disposed.push("b")) });
  expect(services.get(first).name).toBe("a");
  services.dispose();
  expect(disposed).toEqual(["b", "a"]);
  expect(() => services.get(first)).toThrow("No first");
});

test("a patch merges into the state, and listeners hear it at once, until they stop", () => {
  const store = new Store({ count: 0, name: "a" });
  const heard: number[] = [];
  const subscription = store.onDidChange(() => heard.push(store.get().count));
  store.set({ count: 1 });
  store.set((s) => ({ count: s.count + 1 }));
  expect(store.get()).toEqual({ count: 2, name: "a" });
  expect(heard).toEqual([1, 2]);
  subscription.dispose();
  store.set({ count: 3 });
  expect(heard).toEqual([1, 2]);
});
