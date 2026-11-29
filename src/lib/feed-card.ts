// Small display rules for timeline cards, kept out of the component so they
// can be tested without rendering.

/**
 * Bylines feeds send when they have no real author. WordPress and other CMSs
 * fill the author field with the account's role or a template default.
 */
const PLACEHOLDER_AUTHORS = new Set([
  "author",
  "admin",
  "administrator",
  "unknown",
  "staff",
  "editor",
  "guest",
  "none",
  "n/a",
]);

/**
 * The author to show on a card, or null to show none: an empty name, a
 * placeholder, or the feed's own name again (already shown on the card).
 */
export function displayAuthor(
  author: string | null,
  feedTitle: string | null,
): string | null {
  const name = author?.trim();
  if (!name) return null;
  const key = name.toLowerCase();
  if (PLACEHOLDER_AUTHORS.has(key)) return null;
  if (feedTitle && key === feedTitle.trim().toLowerCase()) return null;
  return name;
}

/** Whether a URL points at a YouTube video (not a channel or a playlist). */
export function isYouTubeWatch(url: string): boolean {
  try {
    const p = new URL(url);
    const host = p.hostname.replace(/^www\./, "");
    // youtu.be/<id> short links
    if (host === "youtu.be") return p.pathname.length > 1;
    // youtube.com and subdomains (m., music., …): the common video URL forms
    if (host === "youtube.com" || host.endsWith(".youtube.com")) {
      return (
        (p.pathname === "/watch" && !!p.searchParams.get("v")) ||
        p.pathname.startsWith("/shorts/") ||
        p.pathname.startsWith("/live/") ||
        p.pathname.startsWith("/embed/")
      );
    }
    return false;
  } catch {
    return false;
  }
}

/**
 * "40% read" for an article that was read partway, else null. Below 10% the
 * article was only opened, not read, so a label would be noise.
 */
export function progressLabel(progress: number): string | null {
  if (progress < 0.1 || progress >= 0.97) return null;
  return `${Math.round(progress * 100)}% read`;
}
