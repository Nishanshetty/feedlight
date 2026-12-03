import { useEffect } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getDockBadge } from "../settings";

/** Shows `count` on the Dock icon, or removes the badge (also at zero). */
export async function showDockBadge(count: number): Promise<void> {
  await getCurrentWindow().setBadgeCount(count > 0 ? count : undefined);
}

/**
 * Keeps the Dock badge at the total unread count, unless the user turned the
 * badge off in Settings → Notifications.
 */
export function useDockBadge(unread: number): void {
  useEffect(() => {
    getDockBadge()
      .then((enabled) => showDockBadge(enabled ? unread : 0))
      .catch(console.error);
  }, [unread]);
}
