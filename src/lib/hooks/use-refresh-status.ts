import { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type RefreshStatusPayload = { running: boolean };

/**
 * Whether the Rust crawler is refreshing feeds right now — at launch, on its
 * schedule, or from the refresh button. Asks once on mount (the launch refresh
 * can start before this listens), then follows `feedlight://refresh-status`.
 */
export function useRefreshStatus(): boolean {
  const [running, setRunning] = useState(false);

  useEffect(() => {
    let heardEvent = false;
    const unlisten = listen<RefreshStatusPayload>(
      "feedlight://refresh-status",
      (event) => {
        heardEvent = true;
        setRunning(event.payload.running);
      },
    );
    invoke<boolean>("is_refreshing")
      .then((r) => {
        // An event that arrived meanwhile is newer than this answer.
        if (!heardEvent) setRunning(r);
      })
      .catch(() => {});
    return () => {
      unlisten.then((fn) => fn());
    };
  }, []);

  return running;
}
