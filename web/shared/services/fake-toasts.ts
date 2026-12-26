import type { ToastLook, ToastManager } from "./notification-service";

/** A toast as a test reads it: what the service asked for, and the id it was given. */
export type FakeToast = {
  id: string;
  title: string;
  description?: string;
  timeout?: number;
  data?: ToastLook;
  actionProps?: { children?: string; onClick?: () => void };
  onClose?: () => void;
};

/**
 * A toast manager for tests: every toast added, in order (`titles` for what they said), the ids
 * closed, and `buttons` to press what the toasts offered. Closing one calls its `onClose`, as the
 * page's manager does.
 */
export function fakeToasts() {
  const toasts: FakeToast[] = [];
  const titles: string[] = [];
  const closed: string[] = [];
  const manager = {
    add: (toast: Omit<FakeToast, "id"> & { id?: string }) => {
      const id = toast.id ?? `toast-${toasts.length + 1}`;
      toasts.push({ ...toast, id });
      titles.push(toast.title);
      return id;
    },
    close: (id: string) => {
      closed.push(id);
      toasts.find((t) => t.id === id)?.onClose?.();
    },
  } as unknown as ToastManager;
  const buttons = () => toasts.flatMap((t) => t.actionProps?.onClick ?? []);
  return { manager, toasts, titles, closed, buttons };
}
