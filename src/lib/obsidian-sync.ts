// Keeps saved and highlighted articles as notes in the Obsidian folder chosen in
// Settings. Choosing a folder turns this on; there is no other switch. Notes are
// only created or updated, never deleted.

import { invoke } from "@tauri-apps/api/core";
import {
  getExportableItemIds,
  getHighlightsForItem,
  getItemForExport,
  getItemTakeaways,
  getTagsForItem,
} from "./db";
import {
  OWNED_KEYS,
  buildFrontmatter,
  buildNoteBody,
  noteTitle,
  type NoteInput,
} from "./obsidian-note";
import { getObsidianVaultPath } from "./settings";

const DEBOUNCE_MS = 1500;

const timers = new Map<string, ReturnType<typeof setTimeout>>();
// One write at a time per item, so a manual backfill and a queued sync can't
// both write the same note at once.
const inFlight = new Map<string, Promise<boolean>>();

type NoteListener = (itemId: string, path: string) => void;
type ErrorListener = (error: string | null) => void;
const noteListeners = new Set<NoteListener>();
const errorListeners = new Set<ErrorListener>();
let lastError: string | null = null;

function setLastError(error: string | null) {
  if (error === lastError) return;
  lastError = error;
  for (const l of errorListeners) l(error);
}

/** The most recent sync failure, or null if the last sync worked. */
export function getLastObsidianSyncError(): string | null {
  return lastError;
}

export function onObsidianSyncError(listener: ErrorListener): () => void {
  errorListeners.add(listener);
  return () => {
    errorListeners.delete(listener);
  };
}

/** Called with the note's path whenever an item's note is written. */
export function onObsidianNoteWritten(listener: NoteListener): () => void {
  noteListeners.add(listener);
  return () => {
    noteListeners.delete(listener);
  };
}

async function loadNote(itemId: string): Promise<NoteInput | null> {
  const item = await getItemForExport(itemId);
  if (!item) return null;
  const highlights = await getHighlightsForItem(itemId);
  if (!item.is_starred && highlights.length === 0) return null;
  const [tags, takeaways] = await Promise.all([
    getTagsForItem(itemId),
    getItemTakeaways(itemId),
  ]);
  return {
    itemId,
    title: item.title,
    link: item.link,
    feedTitle: item.feed_title,
    author: item.author,
    publishedAt: item.published_at,
    tags: tags.map((t) => t.name),
    takeaways: takeaways?.takeaways ?? [],
    highlights,
  };
}

/**
 * Writes this item's note now if a folder is set and the item is saved or
 * highlighted. Returns the note's path, or null when nothing was written.
 */
async function syncNow(itemId: string): Promise<string | null> {
  const dir = await getObsidianVaultPath();
  if (!dir) return null;
  const note = await loadNote(itemId);
  if (!note) return null;
  const path = await invoke<string>("sync_note", {
    dir,
    itemId,
    title: noteTitle(note.title),
    ownedKeys: OWNED_KEYS,
    frontmatter: buildFrontmatter(note),
    body: buildNoteBody(note),
  });
  for (const l of noteListeners) l(itemId, path);
  return path;
}

/** Resolves to false when the write failed (the error is kept for Settings). */
function runSync(itemId: string): Promise<boolean> {
  const prev = inFlight.get(itemId) ?? Promise.resolve(true);
  const next: Promise<boolean> = prev
    .then(() => syncNow(itemId))
    .then(
      () => {
        setLastError(null);
        return true;
      },
      (err: unknown) => {
        console.error("Obsidian sync failed:", err);
        setLastError(String(err));
        return false;
      },
    )
    .finally(() => {
      if (inFlight.get(itemId) === next) inFlight.delete(itemId);
    });
  inFlight.set(itemId, next);
  return next;
}

/**
 * Schedules a sync for this item after a short pause, so a burst of changes
 * (several highlights in a row) becomes one write. Safe to call for any item:
 * it does nothing without a folder or for items that aren't saved/highlighted.
 */
export function queueObsidianSync(itemId: string | null | undefined): void {
  if (!itemId) return;
  const existing = timers.get(itemId);
  if (existing) clearTimeout(existing);
  timers.set(
    itemId,
    setTimeout(() => {
      timers.delete(itemId);
      void runSync(itemId);
    }, DEBOUNCE_MS),
  );
}

/**
 * Writes notes for every saved or highlighted item, one at a time.
 * Returns how many failed.
 */
export async function syncAllToObsidian(
  onProgress?: (done: number, total: number) => void,
): Promise<number> {
  const ids = await getExportableItemIds();
  let failed = 0;
  for (let i = 0; i < ids.length; i++) {
    if (!(await runSync(ids[i]))) failed++;
    onProgress?.(i + 1, ids.length);
  }
  if (failed > 0) {
    setLastError(
      `${failed} of ${ids.length} notes failed. ${lastError ?? ""}`.trim(),
    );
  }
  return failed;
}

/** The path of this item's existing note, or null if it has none. */
export async function findObsidianNote(itemId: string): Promise<string | null> {
  const dir = await getObsidianVaultPath();
  if (!dir) return null;
  try {
    const item = await getItemForExport(itemId);
    if (!item) return null;
    return await invoke<string | null>("find_note", {
      dir,
      itemId,
      title: noteTitle(item.title),
    });
  } catch {
    return null;
  }
}
