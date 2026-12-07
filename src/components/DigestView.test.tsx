import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act } from "react";
import { createRoot } from "react-dom/client";
import DigestView from "./DigestView";

// The retry listener cannot be set up (no Tauri internals, or the IPC channel
// is gone). generate() must then show the error, not stay on "Synthesising…".
vi.mock("@tauri-apps/api/event", () => ({
  listen: vi.fn(() => Promise.reject(new Error("listen unavailable"))),
}));

declare global {
  // What React 19's act() checks before it will run outside a test runner.
  var IS_REACT_ACT_ENVIRONMENT: boolean;
}
globalThis.IS_REACT_ACT_ENVIRONMENT = true;

describe("DigestView", () => {
  let container: HTMLDivElement;

  beforeEach(() => {
    container = document.createElement("div");
    document.body.append(container);
  });

  afterEach(() => {
    container.remove();
  });

  it("shows the error when the retry listener cannot be set up", async () => {
    const root = createRoot(container);
    await act(async () => {
      root.render(<DigestView />);
    });

    const button = container.querySelector("button");
    expect(button).not.toBeNull();
    await act(async () => {
      button?.click();
    });

    // The old code awaited listen() before the try, so a rejection escaped
    // generate() and the view stayed disabled on the loading state forever.
    expect(container.textContent).toContain("listen unavailable");
    expect(container.textContent).not.toContain("Synthesising");
  });
});
