/**
 * The weekly newsletter: numbered issues made of articles the user picked
 * while reading, each with a one-line public comment and optionally one quote.
 * Pure functions; storage is in db.ts (newsletter_issues, newsletter_picks).
 */

export type IssueStatus = "draft" | "published";

export type Issue = {
  id: string;
  number: number;
  title: string;
  intro: string;
  status: IssueStatus;
  created_at: string;
  published_at: string | null;
};

export type IssuePick = {
  id: string;
  issue_id: string;
  /** Null once the article is gone (pruned or its feed unsubscribed). */
  item_id: string | null;
  position: number;
  featured: boolean;
  /** The user's public one-liner: why it's worth reading. */
  comment: string;
  /** One highlighted passage to show, or null. */
  quote: string | null;
  /** Snapshot taken when picked. */
  title: string | null;
  link: string | null;
  source: string | null;
  added_at: string;
};

/** A feed article saved or highlighted since the last issue, not yet picked. */
export type Suggestion = {
  item_id: string;
  title: string | null;
  link: string | null;
  feed_title: string | null;
  saved_at: string | null;
  highlight_count: number;
  /** When it was saved or last highlighted, whichever is later. */
  activity_at: string;
};

export const FEEDLIGHT_URL = "https://feedlight.app";

/**
 * Whether an item may go in a newsletter: any feed article, and pages opened
 * with ⌘L (the Saved feed) when they're web pages. PDFs and other local files
 * never: they can be personal.
 */
export function isShareable(
  fromSavedFeed: boolean,
  link: string | null,
): boolean {
  return !fromSavedFeed || isWebLink(link);
}

/**
 * The source shown for a pick: the feed's title, or for a page opened with
 * ⌘L the site's domain ("paulgraham.com") rather than the internal "Saved".
 */
export function pickSource(
  fromSavedFeed: boolean,
  feedTitle: string | null,
  link: string | null,
): string | null {
  if (!fromSavedFeed) return feedTitle;
  if (!link) return null;
  try {
    return new URL(link).hostname.replace(/^www\./, "") || null;
  } catch {
    return null;
  }
}
const DAY_MS = 24 * 60 * 60 * 1000;

/** "Issue #12 · Dec 5" */
export function defaultIssueTitle(number: number, date: Date): string {
  const day = date.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
  });
  return `Issue #${number} · ${day}`;
}

/**
 * Where suggestions start: the last published issue, so nothing falls between
 * issues, or 7 days back for the first one.
 */
export function suggestionsSince(
  lastPublishedAt: string | null,
  now: Date,
): string {
  if (lastPublishedAt) return lastPublishedAt;
  return new Date(now.getTime() - 7 * DAY_MS)
    .toISOString()
    .replace(/\.\d{3}Z$/, "Z");
}

/** The featured pick (at most one) and the rest, each in the user's order. */
export function orderPicks(picks: IssuePick[]): {
  featured: IssuePick | null;
  rest: IssuePick[];
} {
  const sorted = [...picks].sort((a, b) => a.position - b.position);
  const featured = sorted.find((p) => p.featured) ?? null;
  return { featured, rest: sorted.filter((p) => p !== featured) };
}

/**
 * New positions after moving a pick one place up (-1) or down (+1), as the
 * two rows to update, or null when it can't move.
 */
export function swapPositions(
  picks: IssuePick[],
  pickId: string,
  direction: -1 | 1,
): [{ id: string; position: number }, { id: string; position: number }] | null {
  const sorted = [...picks].sort((a, b) => a.position - b.position);
  const i = sorted.findIndex((p) => p.id === pickId);
  const j = i + direction;
  if (i < 0 || j < 0 || j >= sorted.length) return null;
  // Positions may have gaps or ties after removals; use the indices.
  return [
    { id: sorted[i].id, position: j },
    { id: sorted[j].id, position: i },
  ];
}

/** The issue as Markdown, or "" when it has no picks. */
export function buildIssueMarkdown(
  issue: Pick<Issue, "title" | "intro">,
  picks: IssuePick[],
  opts: { footer: boolean },
): string {
  if (picks.length === 0) return "";
  const { featured, rest } = orderPicks(picks);
  const out: string[] = [`# ${inline(issue.title) || "This week's reading"}`];
  const intro = issue.intro.trim();
  if (intro) out.push(intro);

  if (featured) {
    out.push("## ★ Featured", ...pickBlock(featured));
  }
  if (rest.length > 0) {
    out.push(featured ? "## More worth reading" : "## This week's picks");
    for (const p of rest) out.push(...pickBlock(p));
  }
  if (opts.footer) {
    out.push(`---\n\nMade with [Feedlight](${FEEDLIGHT_URL})`);
  }
  return out.join("\n\n") + "\n";
}

function pickBlock(p: IssuePick): string[] {
  const block = [`### ${heading(p)}`];
  const comment = inline(p.comment);
  if (comment) block.push(comment);
  const quote = p.quote?.trim();
  if (quote) {
    block.push(
      quote
        .split(/\r?\n/)
        .map((l) => `> ${l.trim()}`.trimEnd())
        .join("\n"),
    );
  }
  return block;
}

/**
 * "[Title](link) · Source", without a link when there's no web address.
 * Backslashes and brackets in the title are escaped so they can't end the
 * link text early.
 */
function heading(p: IssuePick): string {
  const title = inline(p.title ?? "") || "Untitled";
  const linked = isWebLink(p.link)
    ? `[${title.replace(/([\\[\]])/g, "\\$1")}](${p.link})`
    : title;
  const source = inline(p.source ?? "");
  return source ? `${linked} · ${source}` : linked;
}

function isWebLink(link: string | null): link is string {
  return !!link && /^https?:\/\//i.test(link);
}

/** One line of text, whitespace collapsed. */
function inline(text: string): string {
  return text.replace(/\s+/g, " ").trim();
}
