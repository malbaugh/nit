import { expect, test } from "bun:test";
import { QueryClient } from "@tanstack/react-query";
import { onTestClock, wait } from "../lib/test-clock";
import { Store } from "../state/service";
import {
  DEFAULT_PEEK_HEIGHT,
  DEFAULT_WIDTHS,
  isFilesPanelShown,
  isOutlinePanelShown,
  LayoutService,
  type LayoutSlice,
  type SavedLayout,
} from "./layout-service";

onTestClock();

function setUp(windowWidth = 1600) {
  const store = new Store<LayoutSlice>({
    style: "split",
    imageDiff: false,
    sidebar: true,
    outlineOpen: true,
    narrow: false,
    overlay: null,
    focusMode: false,
    widths: { ...DEFAULT_WIDTHS },
    peekHeight: DEFAULT_PEEK_HEIGHT,
  });
  const narrowQuery = Object.assign(new EventTarget(), { matches: false });
  const saved: Partial<SavedLayout>[] = [];
  const layout = new LayoutService(store, async (l) => void saved.push(l), new QueryClient(), {
    narrowQuery,
    getWindowWidth: () => windowWidth,
  });
  const crossNarrow = (matches: boolean) => narrowQuery.dispatchEvent(Object.assign(new Event("change"), { matches }));
  return { layout, store, saved, crossNarrow };
}

test("a drag through many widths saves once, after it stops", async () => {
  const { layout, saved } = setUp();
  for (let width = 300; width < 320; width++) layout.setPanelWidth("files", width + 0.4);
  expect(saved).toEqual([]);
  await wait(450);
  expect(saved.map((l) => l.files)).toEqual([319]);
  layout.dispose();
});

test("dragging the peek's edge saves its height once, after it stops, and nothing else", async () => {
  const { layout, saved } = setUp();
  for (let height = 400; height < 420; height++) layout.setPeekHeight(height + 0.4);
  expect(saved).toEqual([]);
  await wait(450);
  expect(saved).toEqual([{ peekHeight: 419 }]);
  layout.dispose();
});

test("a narrow window opens panels over the code, unsaved, and widening closes the overlay", async () => {
  const { layout, store, saved, crossNarrow } = setUp();
  crossNarrow(true);
  layout.showPanel("files");
  expect(store.get().overlay).toBe("files");
  expect(store.get().sidebar).toBe(true);
  crossNarrow(false);
  expect(store.get()).toMatchObject({ narrow: false, overlay: null });
  await wait(450);
  expect(saved).toEqual([]); // nothing saved changed
  layout.showPanel("files");
  expect(store.get().sidebar).toBe(false);
  layout.dispose();
});

test("a panel grows only until the code between them would drop below 480px", () => {
  const { layout } = setUp(1200);
  expect(layout.getMaxPanelWidth("files")).toBe(1200 - DEFAULT_WIDTHS.outline - 480);
  expect(setUp(3000).layout.getMaxPanelWidth("files")).toBe(640);
});

test("a change saves only what it changed, so another tab's widths stay", async () => {
  const { layout, saved } = setUp();
  layout.showPanel("files", false);
  layout.setPanelWidth("outline", 300);
  await wait(450);
  expect(saved).toEqual([{ sidebar: false }, { outline: 300 }]);
  layout.dispose();
});

test("a picture's pixel diff is saved, and choosing a style leaves it", async () => {
  const { layout, store, saved } = setUp();
  layout.showImageDiff();
  await wait(450);
  expect(saved).toEqual([{ imageDiff: true }]);
  layout.toggleDiffStyle();
  expect(store.get()).toMatchObject({ style: "unified", imageDiff: false });
  layout.dispose();
});

test("focus mode hides both panels without closing them, unsaved, and asking for a panel leaves it", async () => {
  const { layout, store, saved } = setUp();
  layout.setFocusMode();
  expect(isFilesPanelShown(store.get())).toBe(false);
  expect(isOutlinePanelShown(store.get())).toBe(false);
  expect(store.get()).toMatchObject({ sidebar: true, outlineOpen: true });
  layout.setFocusMode();
  expect(isFilesPanelShown(store.get())).toBe(true);
  layout.setFocusMode(true);
  layout.showPanel("outline");
  expect(store.get().focusMode).toBe(false);
  expect(isOutlinePanelShown(store.get())).toBe(true);
  await wait(450);
  expect(saved).toEqual([]);
  layout.dispose();
});

test("a pane kept away in Settings is saved at once, so a reload right after keeps it, in a narrow window too, where nothing opens over the page", () => {
  const { layout, store, saved, crossNarrow } = setUp();
  crossNarrow(true);
  layout.keepPanel("files", false);
  layout.keepPanel("outline", false);
  expect(store.get()).toMatchObject({ sidebar: false, outlineOpen: false, overlay: null });
  expect(saved).toEqual([{ sidebar: false }, { outlineOpen: false }]);
  layout.dispose();
});
