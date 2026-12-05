/**
 * App-wide announcements so views stay in step whichever one made a change.
 * Each view still writes the change itself; these only tell the others to
 * update what they show.
 *
 * - Saved: an article was saved or unsaved (reader, timeline, Saved view).
 * - Issue: the newsletter draft changed (reader, Newsletter view, sidebar).
 */

const EVENT = "feedlight:saved-changed";
const ISSUE_EVENT = "feedlight:issue-changed";

type Detail = { itemId: string; saved: boolean };

export function announceSaved(itemId: string, saved: boolean): void {
  window.dispatchEvent(
    new CustomEvent<Detail>(EVENT, { detail: { itemId, saved } }),
  );
}

/** Calls `listener` on every change; returns a function that stops it. */
export function onSavedChange(
  listener: (itemId: string, saved: boolean) => void,
): () => void {
  const handler = (e: Event) => {
    const { itemId, saved } = (e as CustomEvent<Detail>).detail;
    listener(itemId, saved);
  };
  window.addEventListener(EVENT, handler);
  return () => window.removeEventListener(EVENT, handler);
}

/** The newsletter draft changed: a pick was added, edited or removed. */
export function announceIssueChanged(): void {
  window.dispatchEvent(new Event(ISSUE_EVENT));
}

/** Calls `listener` on every draft change; returns a function that stops it. */
export function onIssueChange(listener: () => void): () => void {
  window.addEventListener(ISSUE_EVENT, listener);
  return () => window.removeEventListener(ISSUE_EVENT, listener);
}
