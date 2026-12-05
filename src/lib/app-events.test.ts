import { describe, expect, it, vi } from "vitest";
import {
  announceIssueChanged,
  announceSaved,
  onIssueChange,
  onSavedChange,
} from "./app-events";

describe("saved events", () => {
  it("tells every listener which article changed and how", () => {
    const a = vi.fn();
    const b = vi.fn();
    const stopA = onSavedChange(a);
    const stopB = onSavedChange(b);

    announceSaved("item-1", true);
    announceSaved("item-2", false);

    expect(a.mock.calls).toEqual([
      ["item-1", true],
      ["item-2", false],
    ]);
    expect(b).toHaveBeenCalledTimes(2);
    stopA();
    stopB();
  });

  it("stops calling a listener once it unsubscribes", () => {
    const listener = vi.fn();
    const stop = onSavedChange(listener);
    stop();
    announceSaved("item-1", true);
    expect(listener).not.toHaveBeenCalled();
  });

  it("tells listeners when the newsletter draft changes, until they stop", () => {
    const listener = vi.fn();
    const stop = onIssueChange(listener);
    announceIssueChanged();
    stop();
    announceIssueChanged();
    expect(listener).toHaveBeenCalledTimes(1);
  });
});
