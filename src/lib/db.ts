import Database from "@tauri-apps/plugin-sql";
import { v4 as uuidv4 } from "uuid";
import {
  defaultIssueTitle,
  isShareable,
  pickSource,
  swapPositions,
  type Issue,
  type IssuePick,
  type Suggestion,
} from "./newsletter";
import type {
  SubscribedFeed,
  TimelineItem,
  TimelineOptions,
  FeedAnalytics,
  FeedItemInsert,
  DigestItem,
  Highlight,
  HighlightWithArticle,
  Tag,
  TagWithCount,
} from "../types/database";

const DB_PATH = "sqlite:feedlight.db";

let _db: Database | null = null;

async function getDb(): Promise<Database> {
  if (!_db) {
    _db = await Database.load(DB_PATH);
  }
  return _db;
}

// ─── Feeds ────────────────────────────────────────────────────────────────────

export async function getSubscribedFeeds(): Promise<SubscribedFeed[]> {
  const db = await getDb();
  const rows = await db.select<
    Array<{
      id: string;
      url: string;
      title: string | null;
      site_url: string | null;
      last_fetched_at: string | null;
      etag: string | null;
      last_modified: string | null;
      last_error: string | null;
      error_count: number;
      fetch_interval: number;
      created_at: string;
      folder: string | null;
      subscription_id: string;
    }>
  >(
    `SELECT f.*, s.folder, s.id AS subscription_id
     FROM feeds f
     JOIN subscriptions s ON s.feed_id = f.id
     ORDER BY s.folder NULLS LAST, f.title COLLATE NOCASE`,
  );
  return rows;
}

export async function addFeed(
  feedData: {
    id: string;
    url: string;
    title: string | null;
    site_url: string | null;
  },
  folder: string | null,
  subscriptionId: string,
): Promise<void> {
  const db = await getDb();
  // Stamp last_fetched_at now: addFeed is only ever called right after a
  // successful fetch_feed, so the feed has been fetched and shouldn't be flagged
  // as a sync failure before the first background crawl.
  await db.execute(
    `INSERT INTO feeds (id, url, title, site_url, last_fetched_at)
     VALUES ($1, $2, $3, $4, strftime('%Y-%m-%dT%H:%M:%SZ','now'))
     ON CONFLICT (url) DO UPDATE SET
       title           = excluded.title,
       site_url        = excluded.site_url,
       last_fetched_at = excluded.last_fetched_at`,
    [feedData.id, feedData.url, feedData.title, feedData.site_url],
  );
  await db.execute(
    `INSERT INTO subscriptions (id, feed_id, folder) VALUES ($1, $2, $3)
     ON CONFLICT (feed_id) DO NOTHING`,
    [subscriptionId, feedData.id, folder],
  );
}

export async function deleteFeed(feedId: string): Promise<void> {
  const db = await getDb();
  // Cascade deletes subscription; feed row kept if other users existed (future-proof).
  await db.execute(`DELETE FROM subscriptions WHERE feed_id = $1`, [feedId]);
  // Remove feed only if no other subscriptions reference it (none in single-user, but safe).
  await db.execute(
    `DELETE FROM feeds WHERE id = $1
     AND NOT EXISTS (SELECT 1 FROM subscriptions WHERE feed_id = $2)`,
    [feedId, feedId],
  );
}

export async function updateFeedFolder(
  feedId: string,
  folder: string | null,
): Promise<void> {
  const db = await getDb();
  await db.execute(`UPDATE subscriptions SET folder = $1 WHERE feed_id = $2`, [
    folder,
    feedId,
  ]);
}

/**
 * Factory reset: removes every row from all data tables, returning the database
 * to its first-launch (empty) state. Deletes are run in FK-safe dependency order
 * so the wipe is complete regardless of whether the `foreign_keys` pragma is on.
 */
export async function eraseAllData(): Promise<void> {
  const db = await getDb();
  for (const table of [
    "newsletter_picks",
    "newsletter_issues",
    "highlights",
    "item_takeaways",
    "item_content",
    "item_states",
    "feed_items",
    "subscriptions",
    "feeds",
  ]) {
    await db.execute(`DELETE FROM ${table}`);
  }
}

/** Most recent successful sync time across subscribed feeds (excludes the reserved
 *  saved-articles feed, which has no subscription). Null if nothing has synced. */
export async function getLastSyncedAt(): Promise<string | null> {
  const db = await getDb();
  const rows = await db.select<Array<{ t: string | null }>>(
    `SELECT MAX(f.last_fetched_at) AS t
     FROM feeds f JOIN subscriptions s ON s.feed_id = f.id`,
  );
  return rows[0]?.t ?? null;
}

// ─── Tags ─────────────────────────────────────────────────────────────────────

/** Find-or-create a tag by its normalized (lowercased/trimmed) name. */
export async function upsertTag(name: string): Promise<Tag | null> {
  const norm = name.trim().toLowerCase();
  if (!norm) return null;
  const db = await getDb();
  const found = await db.select<Tag[]>(
    `SELECT id, name FROM tags WHERE name_norm = $1`,
    [norm],
  );
  if (found[0]) return found[0];
  await db.execute(
    `INSERT INTO tags (id, name, name_norm) VALUES ($1, $2, $3) ON CONFLICT(name_norm) DO NOTHING`,
    [uuidv4(), name.trim(), norm],
  );
  const rows = await db.select<Tag[]>(
    `SELECT id, name FROM tags WHERE name_norm = $1`,
    [norm],
  );
  return rows[0] ?? null;
}

/** All tags with usage counts (count may be 0, e.g. an unused feed default).
 *  Callers that only want in-use tags (the sidebar) filter on count themselves;
 *  autocomplete wants the full list. */
export async function listTags(): Promise<TagWithCount[]> {
  const db = await getDb();
  return db.select<TagWithCount[]>(
    `SELECT t.id, t.name, COUNT(it.item_id) AS count
     FROM tags t LEFT JOIN item_tags it ON it.tag_id = t.id
     GROUP BY t.id
     ORDER BY count DESC, t.name COLLATE NOCASE`,
  );
}

export async function getTagsForItem(itemId: string): Promise<Tag[]> {
  const db = await getDb();
  return db.select<Tag[]>(
    `SELECT t.id, t.name FROM item_tags it JOIN tags t ON t.id = it.tag_id
     WHERE it.item_id = $1 ORDER BY t.name COLLATE NOCASE`,
    [itemId],
  );
}

/** Add a manual tag to an item (find-or-create the tag first). */
export async function addTagToItem(
  itemId: string,
  name: string,
): Promise<Tag | null> {
  const tag = await upsertTag(name);
  if (!tag) return null;
  const db = await getDb();
  // Manual wins: promote an existing feed / feed_default row to 'manual'.
  await db.execute(
    `INSERT INTO item_tags (item_id, tag_id, source) VALUES ($1, $2, 'manual')
     ON CONFLICT(item_id, tag_id) DO UPDATE SET source = 'manual'`,
    [itemId, tag.id],
  );
  return tag;
}

export async function removeTagFromItem(
  itemId: string,
  tagId: string,
): Promise<void> {
  const db = await getDb();
  await db.execute(`DELETE FROM item_tags WHERE item_id = $1 AND tag_id = $2`, [
    itemId,
    tagId,
  ]);
}

export async function getFeedDefaultTags(feedId: string): Promise<Tag[]> {
  const db = await getDb();
  return db.select<Tag[]>(
    `SELECT t.id, t.name FROM feed_default_tags fdt JOIN tags t ON t.id = fdt.tag_id
     WHERE fdt.feed_id = $1 ORDER BY t.name COLLATE NOCASE`,
    [feedId],
  );
}

/** Replace a feed's default tags with the given set (find-or-create each). */
export async function setFeedDefaultTags(
  feedId: string,
  names: string[],
): Promise<void> {
  const db = await getDb();
  const ids: string[] = [];
  for (const n of names) {
    const tag = await upsertTag(n);
    if (tag) ids.push(tag.id);
  }
  // Atomic replace so a mid-way failure can't leave a partial default-tag set.
  await db.execute("BEGIN");
  try {
    await db.execute(`DELETE FROM feed_default_tags WHERE feed_id = $1`, [
      feedId,
    ]);
    for (const id of ids) {
      await db.execute(
        `INSERT OR IGNORE INTO feed_default_tags (feed_id, tag_id) VALUES ($1, $2)`,
        [feedId, id],
      );
    }
    await db.execute("COMMIT");
  } catch (e) {
    await db.execute("ROLLBACK");
    throw e;
  }
}

// ─── Timeline ─────────────────────────────────────────────────────────────────

export async function getTimelineItems(
  opts: TimelineOptions,
): Promise<TimelineItem[]> {
  const {
    feedIds,
    cursor,
    since,
    limit,
    unreadOnly,
    starredOnly,
    query,
    tagId,
  } = opts;

  if (feedIds.length === 0) return [];

  const db = await getDb();
  const placeholders = feedIds.map((_, i) => `$${i + 1}`).join(", ");
  const baseParams: unknown[] = [...feedIds];

  let idx = feedIds.length + 1;
  baseParams.push(cursor);
  const cursorParam = `$${idx++}`;

  let sinceClause = "";
  if (since) {
    baseParams.push(since);
    sinceClause = `AND fi.published_at >= $${idx++}`;
  }

  let unreadClause = "";
  if (unreadOnly) {
    unreadClause = `AND COALESCE(ist.is_read, 0) = 0`;
  }

  let starredClause = "";
  if (starredOnly) {
    starredClause = `AND COALESCE(ist.is_starred, 0) = 1`;
  }

  let searchClause = "";
  if (query?.trim()) {
    const escaped = query.trim().replace(/[\\%_]/g, (c) => `\\${c}`);
    baseParams.push(`%${escaped}%`);
    searchClause = `AND (fi.title LIKE $${idx} ESCAPE '\\' OR fi.content LIKE $${idx} ESCAPE '\\')`;
    idx++;
  }

  let tagClause = "";
  if (tagId) {
    baseParams.push(tagId);
    tagClause = `AND EXISTS (SELECT 1 FROM item_tags itf WHERE itf.item_id = fi.id AND itf.tag_id = $${idx++})`;
  }

  const rows = await db.select<
    Array<{
      id: string;
      title: string | null;
      link: string | null;
      content: string | null;
      published_at: string | null;
      feed_id: string;
      author: string | null;
      thumbnail_url: string | null;
      feed_title: string | null;
      is_read: number;
      is_saved: number;
      is_starred: number;
      read_progress: number;
      tags: string | null;
    }>
  >(
    `SELECT
       fi.id, fi.title, fi.link, fi.content, fi.published_at,
       fi.feed_id, fi.author, fi.thumbnail_url,
       f.title AS feed_title,
       COALESCE(ist.is_read,    0) AS is_read,
       COALESCE(ist.is_saved,   0) AS is_saved,
       COALESCE(ist.is_starred, 0) AS is_starred,
       COALESCE(ist.read_progress, 0) AS read_progress,
       GROUP_CONCAT(t.name, char(31)) AS tags
     FROM feed_items fi
     JOIN feeds f ON f.id = fi.feed_id
     LEFT JOIN item_states ist ON ist.item_id = fi.id
     LEFT JOIN item_tags it ON it.item_id = fi.id
     LEFT JOIN tags t ON t.id = it.tag_id
     WHERE fi.feed_id IN (${placeholders})
       AND fi.published_at < ${cursorParam}
       ${sinceClause}
       ${unreadClause}
       ${starredClause}
       ${searchClause}
       ${tagClause}
     GROUP BY fi.id
     ORDER BY fi.published_at DESC
     LIMIT $${idx}`,
    [...baseParams, limit],
  );

  return rows.map((r) => ({
    ...r,
    is_read: r.is_read === 1,
    is_saved: r.is_saved === 1,
    is_starred: r.is_starred === 1,
    tags: r.tags ? r.tags.split(String.fromCharCode(31)) : [],
  }));
}

export async function getTotalUnreadCount(
  feedIds: string[],
  since: string | null = null,
): Promise<number> {
  if (feedIds.length === 0) return 0;
  const db = await getDb();
  const placeholders = feedIds.map((_, i) => `$${i + 1}`).join(", ");
  const params: unknown[] = [...feedIds];

  let sinceClause = "";
  if (since) {
    params.push(since);
    sinceClause = `AND fi.published_at >= $${params.length}`;
  }

  const rows = await db.select<Array<{ count: number }>>(
    `SELECT COUNT(*) AS count
     FROM feed_items fi
     LEFT JOIN item_states ist ON ist.item_id = fi.id
     WHERE fi.feed_id IN (${placeholders})
       ${sinceClause}
       AND COALESCE(ist.is_read, 0) = 0`,
    params,
  );
  return rows[0]?.count ?? 0;
}

export async function getUnreadCountsByFeed(
  feedIds: string[],
): Promise<Record<string, number>> {
  if (feedIds.length === 0) return {};
  const db = await getDb();
  const placeholders = feedIds.map((_, i) => `$${i + 1}`).join(", ");

  const rows = await db.select<Array<{ feed_id: string; count: number }>>(
    `SELECT fi.feed_id, COUNT(*) AS count
     FROM feed_items fi
     LEFT JOIN item_states ist ON ist.item_id = fi.id
     WHERE fi.feed_id IN (${placeholders})
       AND COALESCE(ist.is_read, 0) = 0
     GROUP BY fi.feed_id`,
    [...feedIds],
  );
  return Object.fromEntries(rows.map((r) => [r.feed_id, r.count]));
}

// ─── Item states ──────────────────────────────────────────────────────────────

export async function upsertItemState(
  itemId: string,
  patch: Partial<{
    is_read: boolean;
    is_saved: boolean;
    is_starred: boolean;
    read_progress: number;
  }>,
): Promise<void> {
  const db = await getDb();
  // starred_at records when the item was saved: set when is_starred turns on,
  // kept while it stays on, cleared when it turns off, untouched otherwise.
  // In the DO UPDATE branch, bare column names are the row's values before
  // this update.
  await db.execute(
    `INSERT INTO item_states (item_id, is_read, is_saved, is_starred, read_progress, updated_at, starred_at)
     VALUES ($1, COALESCE($2, 0), COALESCE($3, 0), COALESCE($4, 0), COALESCE($5, 0), strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
             CASE WHEN $4 = 1 THEN strftime('%Y-%m-%dT%H:%M:%SZ', 'now') END)
     ON CONFLICT (item_id) DO UPDATE SET
       is_read       = COALESCE($2, is_read),
       is_saved      = COALESCE($3, is_saved),
       is_starred    = COALESCE($4, is_starred),
       read_progress = COALESCE($5, read_progress),
       updated_at    = strftime('%Y-%m-%dT%H:%M:%SZ', 'now'),
       starred_at    = CASE
                         WHEN $4 IS NULL THEN starred_at
                         WHEN $4 = 0 THEN NULL
                         WHEN is_starred = 1 AND starred_at IS NOT NULL THEN starred_at
                         ELSE strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
                       END`,
    [
      itemId,
      patch.is_read !== undefined ? (patch.is_read ? 1 : 0) : null,
      patch.is_saved !== undefined ? (patch.is_saved ? 1 : 0) : null,
      patch.is_starred !== undefined ? (patch.is_starred ? 1 : 0) : null,
      patch.read_progress ?? null,
    ],
  );
}

/**
 * Whether an item comes from a feed (rather than the ⌘L Saved feed), whether
 * it's saved (starred), and whether it may go in the newsletter (feed
 * articles and ⌘L web pages, never PDFs).
 */
export async function getItemSaveState(
  itemId: string,
): Promise<{ feedArticle: boolean; saved: boolean; shareable: boolean }> {
  const db = await getDb();
  const rows = await db.select<
    Array<{ feed_id: string; link: string | null; is_starred: number }>
  >(
    `SELECT fi.feed_id, fi.link, COALESCE(ist.is_starred, 0) AS is_starred
       FROM feed_items fi LEFT JOIN item_states ist ON ist.item_id = fi.id
      WHERE fi.id = $1`,
    [itemId],
  );
  const row = rows[0];
  return {
    feedArticle: !!row && row.feed_id !== SAVED_FEED_ID,
    saved: row?.is_starred === 1,
    shareable: !!row && isShareable(row.feed_id === SAVED_FEED_ID, row.link),
  };
}

export async function getItemProgress(itemId: string): Promise<number> {
  const db = await getDb();
  const rows = await db.select<Array<{ read_progress: number }>>(
    `SELECT read_progress FROM item_states WHERE item_id = $1`,
    [itemId],
  );
  return rows[0]?.read_progress ?? 0;
}

export async function markAllRead(
  feedIds: string[],
  since: string | null,
): Promise<void> {
  if (feedIds.length === 0) return;
  const db = await getDb();
  const placeholders = feedIds.map((_, i) => `$${i + 1}`).join(", ");
  const params: unknown[] = [...feedIds];

  let sinceClause = "";
  if (since) {
    params.push(since);
    sinceClause = `AND fi.published_at >= $${params.length}`;
  }

  await db.execute(
    `INSERT INTO item_states (item_id, is_read, updated_at)
     SELECT fi.id, 1, strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
     FROM feed_items fi
     WHERE fi.feed_id IN (${placeholders}) ${sinceClause}
     ON CONFLICT (item_id) DO UPDATE SET
       is_read    = 1,
       updated_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')`,
    params,
  );
}

// ─── Feed items (used by crawler) ─────────────────────────────────────────────

export async function upsertFeedItems(items: FeedItemInsert[]): Promise<void> {
  if (items.length === 0) return;
  const db = await getDb();
  for (const item of items) {
    await db.execute(
      `INSERT INTO feed_items
         (id, feed_id, title, link, content, published_at, guid, author, thumbnail_url)
       VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)
       ON CONFLICT (feed_id, guid) DO UPDATE SET
         title         = excluded.title,
         link          = excluded.link,
         content       = excluded.content,
         author        = excluded.author,
         thumbnail_url = excluded.thumbnail_url`,
      [
        item.id,
        item.feed_id,
        item.title,
        item.link,
        item.content,
        item.published_at,
        item.guid,
        item.author,
        item.thumbnail_url,
      ],
    );
  }
}

export async function updateFeedMeta(
  feedId: string,
  meta: { last_fetched_at: string; etag: string | null },
): Promise<void> {
  const db = await getDb();
  await db.execute(
    `UPDATE feeds SET last_fetched_at = $1, etag = $2 WHERE id = $3`,
    [meta.last_fetched_at, meta.etag, feedId],
  );
}

// ─── Highlights ───────────────────────────────────────────────────────────────

export async function getHighlightsForItem(
  itemId: string,
): Promise<Highlight[]> {
  const db = await getDb();
  return db.select<Highlight[]>(
    `SELECT * FROM highlights WHERE item_id = $1 ORDER BY created_at ASC`,
    [itemId],
  );
}

export async function addHighlight(h: {
  id: string;
  item_id: string;
  quote: string;
  prefix: string | null;
  suffix: string | null;
  note: string | null;
}): Promise<void> {
  const db = await getDb();
  await db.execute(
    `INSERT INTO highlights (id, item_id, quote, prefix, suffix, note)
     VALUES ($1, $2, $3, $4, $5, $6)`,
    [h.id, h.item_id, h.quote, h.prefix, h.suffix, h.note],
  );
}

export async function updateHighlightNote(
  id: string,
  note: string | null,
): Promise<void> {
  const db = await getDb();
  await db.execute(`UPDATE highlights SET note = $1 WHERE id = $2`, [note, id]);
}

export async function deleteHighlight(id: string): Promise<void> {
  const db = await getDb();
  await db.execute(`DELETE FROM highlights WHERE id = $1`, [id]);
}

export async function getAllHighlights(): Promise<HighlightWithArticle[]> {
  const db = await getDb();
  return db.select<HighlightWithArticle[]>(
    `SELECT h.*, fi.title AS article_title, fi.link AS article_link, f.title AS feed_title
     FROM highlights h
     JOIN feed_items fi ON fi.id = h.item_id
     JOIN feeds f ON f.id = fi.feed_id
     ORDER BY h.created_at DESC`,
  );
}

// ─── Weekly newsletter ────────────────────────────────────────────────────────
// Issues are numbered; at most one is a draft (a unique index enforces it).
// Picks snapshot the article's title, link and source, so published issues
// survive pruning and unsubscribing. Feed articles and web pages opened with
// ⌘L can be picked; PDFs and other local files can't (see isShareable).

type IssueRow = Omit<Issue, "status"> & { status: string };
type PickRow = Omit<IssuePick, "featured"> & { featured: number };

const toIssue = (r: IssueRow): Issue => ({
  ...r,
  status: r.status === "published" ? "published" : "draft",
});
const toPick = (r: PickRow): IssuePick => ({
  ...r,
  featured: r.featured === 1,
});

export async function getDraftIssue(): Promise<Issue | null> {
  const db = await getDb();
  const rows = await db.select<IssueRow[]>(
    `SELECT * FROM newsletter_issues WHERE status = 'draft' LIMIT 1`,
  );
  return rows[0] ? toIssue(rows[0]) : null;
}

/** The current draft, starting the next numbered issue if there is none. */
export async function getOrCreateDraft(): Promise<Issue> {
  const existing = await getDraftIssue();
  if (existing) return existing;
  const db = await getDb();
  const [{ next }] = await db.select<Array<{ next: number }>>(
    `SELECT COALESCE(MAX(number), 0) + 1 AS next FROM newsletter_issues`,
  );
  // OR IGNORE: if another caller created the draft first, use theirs.
  await db.execute(
    `INSERT OR IGNORE INTO newsletter_issues (id, number, title) VALUES ($1, $2, $3)`,
    [uuidv4(), next, defaultIssueTitle(next, new Date())],
  );
  const created = await getDraftIssue();
  if (!created) throw new Error("Couldn't start a new issue.");
  return created;
}

export async function updateIssue(
  id: string,
  patch: { title?: string; intro?: string },
): Promise<void> {
  const db = await getDb();
  await db.execute(
    `UPDATE newsletter_issues
        SET title = COALESCE($2, title), intro = COALESCE($3, intro)
      WHERE id = $1`,
    [id, patch.title ?? null, patch.intro ?? null],
  );
}

export async function publishIssue(id: string): Promise<void> {
  const db = await getDb();
  await db.execute(
    `UPDATE newsletter_issues
        SET status = 'published',
            published_at = strftime('%Y-%m-%dT%H:%M:%SZ', 'now')
      WHERE id = $1 AND status = 'draft'`,
    [id],
  );
}

export async function listPublishedIssues(): Promise<Issue[]> {
  const db = await getDb();
  const rows = await db.select<IssueRow[]>(
    `SELECT * FROM newsletter_issues WHERE status = 'published'
      ORDER BY number DESC`,
  );
  return rows.map(toIssue);
}

/** When the last issue was published, or null before the first. */
export async function getLastPublishedAt(): Promise<string | null> {
  const db = await getDb();
  const rows = await db.select<Array<{ at: string | null }>>(
    `SELECT MAX(published_at) AS at FROM newsletter_issues WHERE status = 'published'`,
  );
  return rows[0]?.at ?? null;
}

export async function getIssuePicks(issueId: string): Promise<IssuePick[]> {
  const db = await getDb();
  const rows = await db.select<PickRow[]>(
    `SELECT * FROM newsletter_picks WHERE issue_id = $1 ORDER BY position, added_at`,
    [issueId],
  );
  return rows.map(toPick);
}

export async function getDraftPickCount(): Promise<number> {
  const db = await getDb();
  const rows = await db.select<Array<{ n: number }>>(
    `SELECT COUNT(*) AS n FROM newsletter_picks p
       JOIN newsletter_issues i ON i.id = p.issue_id
      WHERE i.status = 'draft'`,
  );
  return rows[0]?.n ?? 0;
}

/** This article's pick in the current draft, or null. */
export async function getDraftPickFor(
  itemId: string,
): Promise<IssuePick | null> {
  const db = await getDb();
  const rows = await db.select<PickRow[]>(
    `SELECT p.* FROM newsletter_picks p
       JOIN newsletter_issues i ON i.id = p.issue_id
      WHERE i.status = 'draft' AND p.item_id = $1`,
    [itemId],
  );
  return rows[0] ? toPick(rows[0]) : null;
}

/**
 * Adds an article to the current draft (a no-op if it's already in): a feed
 * article, or a web page opened with ⌘L. PDFs and other files are refused.
 */
export async function addPick(itemId: string): Promise<IssuePick> {
  const db = await getDb();
  const [row] = await db.select<
    Array<{
      feed_id: string;
      title: string | null;
      link: string | null;
      feed_title: string | null;
    }>
  >(
    `SELECT fi.feed_id, fi.title, fi.link, f.title AS feed_title
       FROM feed_items fi JOIN feeds f ON f.id = fi.feed_id
      WHERE fi.id = $1`,
    [itemId],
  );
  const fromSavedFeed = row?.feed_id === SAVED_FEED_ID;
  if (!row || !isShareable(fromSavedFeed, row.link)) {
    throw new Error("PDFs and other files can't be added to the newsletter.");
  }
  const article = {
    title: row.title,
    link: row.link,
    source: pickSource(fromSavedFeed, row.feed_title, row.link),
  };
  const issue = await getOrCreateDraft();
  await db.execute(
    `INSERT INTO newsletter_picks (id, issue_id, item_id, position, title, link, source)
     VALUES ($1, $2, $3,
             (SELECT COALESCE(MAX(position), -1) + 1 FROM newsletter_picks WHERE issue_id = $2),
             $4, $5, $6)
     ON CONFLICT (issue_id, item_id) DO NOTHING`,
    [uuidv4(), issue.id, itemId, article.title, article.link, article.source],
  );
  const pick = await getDraftPickFor(itemId);
  if (!pick) throw new Error("Couldn't add the article.");
  return pick;
}

/** Edits a pick. Featuring one un-features the others in its issue. */
export async function updatePick(
  pick: Pick<IssuePick, "id" | "issue_id">,
  patch: { comment?: string; quote?: string | null; featured?: boolean },
): Promise<void> {
  const db = await getDb();
  if (patch.featured) {
    await db.execute(
      `UPDATE newsletter_picks SET featured = 0 WHERE issue_id = $1`,
      [pick.issue_id],
    );
  }
  await db.execute(
    `UPDATE newsletter_picks
        SET comment  = COALESCE($2, comment),
            quote    = CASE WHEN $3 = 1 THEN $4 ELSE quote END,
            featured = COALESCE($5, featured)
      WHERE id = $1`,
    [
      pick.id,
      patch.comment ?? null,
      "quote" in patch ? 1 : 0,
      patch.quote ?? null,
      patch.featured === undefined ? null : patch.featured ? 1 : 0,
    ],
  );
}

export async function removePick(pickId: string): Promise<void> {
  const db = await getDb();
  await db.execute(`DELETE FROM newsletter_picks WHERE id = $1`, [pickId]);
}

/** Moves a pick one place up (-1) or down (+1) within its issue. */
export async function movePick(
  picks: IssuePick[],
  pickId: string,
  direction: -1 | 1,
): Promise<void> {
  const swap = swapPositions(picks, pickId, direction);
  if (!swap) return;
  const db = await getDb();
  for (const { id, position } of swap) {
    await db.execute(
      `UPDATE newsletter_picks SET position = $2 WHERE id = $1`,
      [id, position],
    );
  }
}

/**
 * Articles saved or highlighted since `since` that aren't in the draft yet:
 * candidates the user can add with one click. Feed articles and ⌘L web pages,
 * never PDFs. Newest activity first.
 */
export async function getNewsletterSuggestions(
  since: string,
): Promise<Suggestion[]> {
  const db = await getDb();
  const rows = await db.select<Array<Suggestion & { feed_id: string }>>(
    `SELECT fi.id AS item_id, fi.feed_id, fi.title, fi.link, f.title AS feed_title,
            CASE WHEN ist.is_starred = 1 THEN ist.starred_at END AS saved_at,
            (SELECT COUNT(*) FROM highlights h WHERE h.item_id = fi.id) AS highlight_count,
            MAX(COALESCE(CASE WHEN ist.is_starred = 1 THEN ist.starred_at END, ''),
                COALESCE((SELECT MAX(h.created_at) FROM highlights h WHERE h.item_id = fi.id), ''))
              AS activity_at
       FROM feed_items fi
       JOIN feeds f ON f.id = fi.feed_id
       LEFT JOIN item_states ist ON ist.item_id = fi.id
      WHERE (fi.feed_id <> $2 OR fi.link LIKE 'http://%' OR fi.link LIKE 'https://%')
        AND ((ist.is_starred = 1 AND ist.starred_at >= $1)
             OR EXISTS (SELECT 1 FROM highlights h
                         WHERE h.item_id = fi.id AND h.created_at >= $1))
        AND NOT EXISTS (SELECT 1 FROM newsletter_picks p
                          JOIN newsletter_issues i ON i.id = p.issue_id
                         WHERE i.status = 'draft' AND p.item_id = fi.id)
      ORDER BY activity_at DESC
      LIMIT 50`,
    [since, SAVED_FEED_ID],
  );
  // The SQL LIKE is a pre-filter; isShareable is the rule.
  return rows
    .filter((r) => isShareable(r.feed_id === SAVED_FEED_ID, r.link))
    .map(({ feed_id, ...r }) => ({
      ...r,
      feed_title: pickSource(feed_id === SAVED_FEED_ID, r.feed_title, r.link),
    }));
}

export type ArchivedContent = {
  title: string;
  byline: string | null;
  siteName: string | null;
  content: string; // sanitized article HTML
};

export async function getItemContent(
  itemId: string,
): Promise<ArchivedContent | null> {
  const db = await getDb();
  const rows = await db.select<Array<{ content_json: string }>>(
    `SELECT content_json FROM item_content WHERE item_id = $1`,
    [itemId],
  );
  if (!rows[0]) return null;
  try {
    return JSON.parse(rows[0].content_json) as ArchivedContent;
  } catch {
    return null;
  }
}

export async function setItemContent(
  itemId: string,
  content: ArchivedContent,
): Promise<void> {
  const db = await getDb();
  await db.execute(
    `INSERT INTO item_content (item_id, content_json) VALUES ($1, $2)
     ON CONFLICT (item_id) DO NOTHING`,
    [itemId, JSON.stringify(content)],
  );
}

// ─── Key takeaways cache ────────────────────────────────────────────────────────

export async function getItemTakeaways(
  itemId: string,
): Promise<{ takeaways: string[]; model: string | null } | null> {
  const db = await getDb();
  const rows = await db.select<
    Array<{ takeaways_json: string; model: string | null }>
  >(`SELECT takeaways_json, model FROM item_takeaways WHERE item_id = $1`, [
    itemId,
  ]);
  if (!rows[0]) return null;
  try {
    return {
      takeaways: JSON.parse(rows[0].takeaways_json) as string[],
      model: rows[0].model,
    };
  } catch {
    return null;
  }
}

export async function setItemTakeaways(
  itemId: string,
  takeaways: string[],
  model: string | null,
): Promise<void> {
  const db = await getDb();
  await db.execute(
    `INSERT INTO item_takeaways (item_id, takeaways_json, model, created_at)
     VALUES ($1, $2, $3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))
     ON CONFLICT (item_id) DO UPDATE SET
       takeaways_json = excluded.takeaways_json,
       model          = excluded.model,
       created_at     = excluded.created_at`,
    [itemId, JSON.stringify(takeaways), model],
  );
}

// ─── Analytics ────────────────────────────────────────────────────────────────

export async function getFeedAnalytics(): Promise<FeedAnalytics[]> {
  const db = await getDb();
  return db.select<FeedAnalytics[]>(
    `SELECT
       f.id                                                AS feed_id,
       f.title                                             AS feed_title,
       f.url                                               AS feed_url,
       f.site_url,
       s.folder,
       COUNT(fi.id)                                        AS total_items,
       SUM(CASE WHEN ist.is_read    = 1 THEN 1 ELSE 0 END) AS read_items,
       SUM(CASE WHEN ist.is_starred = 1 THEN 1 ELSE 0 END) AS starred_items,
       f.last_fetched_at,
       f.fetch_interval,
       f.last_error,
       f.error_count,
       MIN(fi.published_at)                                AS oldest_item_date,
       MAX(fi.published_at)                                AS newest_item_date
     FROM subscriptions s
     JOIN feeds f ON f.id = s.feed_id
     LEFT JOIN feed_items fi  ON fi.feed_id  = f.id
     LEFT JOIN item_states ist ON ist.item_id = fi.id
     GROUP BY f.id, f.title, f.url, f.site_url, s.folder,
              f.last_fetched_at, f.fetch_interval, f.last_error, f.error_count
     ORDER BY f.title COLLATE NOCASE`,
  );
}

// ─── Digest ───────────────────────────────────────────────────────────────────

export async function get24hItems(): Promise<DigestItem[]> {
  const db = await getDb();
  const since = new Date(Date.now() - 24 * 60 * 60 * 1000).toISOString();
  return db.select<DigestItem[]>(
    `SELECT fi.id, fi.title, fi.link, fi.content, fi.published_at,
            fi.feed_id, f.title AS feed_title
     FROM feed_items fi
     JOIN subscriptions s ON s.feed_id = fi.feed_id
     JOIN feeds f ON f.id = fi.feed_id
     WHERE fi.published_at >= $1
     ORDER BY fi.published_at DESC`,
    [since],
  );
}

// ─── Saved articles ─────────────────────────────────────────────────────────────
// "Saved" unifies starred feed items and saved external (⌘L) articles. External
// articles are stored as feed_items under a reserved, never-subscribed feed so
// they share the existing item_states (is_starred) and item_content machinery —
// which keeps them out of the sidebar feed list, analytics, and unread counts.

export const SAVED_FEED_ID = "__saved__";

async function ensureSavedFeed(db: Database): Promise<void> {
  await db.execute(
    `INSERT OR IGNORE INTO feeds (id, url, title, last_fetched_at)
     VALUES ($1, $2, $3, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'))`,
    [SAVED_FEED_ID, "feedlight://saved", "Saved"],
  );
}

/**
 * Saves an external article (one with no feed item of its own) so it appears in
 * the Saved view. Idempotent per URL: re-saving reuses the existing row. The
 * extracted content is archived so reopening is instant and survives link rot.
 */
export async function saveExternalArticle(article: {
  url: string;
  title: string | null;
  content: ArchivedContent | null;
}): Promise<string> {
  const db = await getDb();
  await ensureSavedFeed(db);
  const existing = await db.select<Array<{ id: string }>>(
    `SELECT id FROM feed_items WHERE feed_id = $1 AND guid = $2`,
    [SAVED_FEED_ID, article.url],
  );
  const id = existing[0]?.id ?? uuidv4();
  await db.execute(
    `INSERT INTO feed_items (id, feed_id, title, link, content, published_at, guid)
     VALUES ($1, $2, $3, $4, NULL, strftime('%Y-%m-%dT%H:%M:%SZ', 'now'), $5)
     ON CONFLICT (feed_id, guid) DO UPDATE SET
       title = excluded.title,
       link  = excluded.link`,
    [id, SAVED_FEED_ID, article.title, article.url, article.url],
  );
  await upsertItemState(id, { is_starred: true });
  if (article.content) await setItemContent(id, article.content);
  return id;
}

/** The saved item's id for a given external URL, or null if not saved. */
export async function getSavedArticleId(url: string): Promise<string | null> {
  const db = await getDb();
  const rows = await db.select<Array<{ id: string }>>(
    `SELECT id FROM feed_items WHERE feed_id = $1 AND guid = $2`,
    [SAVED_FEED_ID, url],
  );
  return rows[0]?.id ?? null;
}

export async function isArticleSaved(url: string): Promise<boolean> {
  const db = await getDb();
  const rows = await db.select<Array<{ c: number }>>(
    `SELECT COUNT(*) AS c FROM feed_items fi
     JOIN item_states ist ON ist.item_id = fi.id
     WHERE fi.feed_id = $1 AND fi.guid = $2 AND ist.is_starred = 1`,
    [SAVED_FEED_ID, url],
  );
  return (rows[0]?.c ?? 0) > 0;
}

export async function removeSavedArticleByUrl(url: string): Promise<void> {
  const db = await getDb();
  // Cascade clears item_states + item_content for this saved article.
  await db.execute(`DELETE FROM feed_items WHERE feed_id = $1 AND guid = $2`, [
    SAVED_FEED_ID,
    url,
  ]);
}

/**
 * Removes an item from the Saved view. External saved articles are deleted
 * outright (cleanup); real feed items just have their saved flag cleared so they
 * remain in their feed.
 */
export async function unsaveItem(item: {
  id: string;
  feed_id: string;
}): Promise<void> {
  if (item.feed_id === SAVED_FEED_ID) {
    const db = await getDb();
    await db.execute(`DELETE FROM feed_items WHERE id = $1`, [item.id]);
  } else {
    await upsertItemState(item.id, { is_starred: false });
  }
}

/** What an Obsidian note needs about one item, or null if the item is gone. */
export async function getItemForExport(itemId: string): Promise<{
  id: string;
  title: string | null;
  link: string | null;
  author: string | null;
  published_at: string | null;
  feed_title: string | null;
  is_starred: boolean;
} | null> {
  const db = await getDb();
  const rows = await db.select<
    Array<{
      id: string;
      title: string | null;
      link: string | null;
      author: string | null;
      published_at: string | null;
      feed_title: string | null;
      is_starred: number;
    }>
  >(
    `SELECT fi.id, fi.title, fi.link, fi.author, fi.published_at,
       CASE WHEN fi.feed_id = $2 THEN NULL ELSE f.title END AS feed_title,
       COALESCE(ist.is_starred, 0) AS is_starred
     FROM feed_items fi
     JOIN feeds f ON f.id = fi.feed_id
     LEFT JOIN item_states ist ON ist.item_id = fi.id
     WHERE fi.id = $1`,
    [itemId, SAVED_FEED_ID],
  );
  const r = rows[0];
  return r ? { ...r, is_starred: r.is_starred === 1 } : null;
}

/** Ids of every saved or highlighted item: the ones kept as Obsidian notes. */
export async function getExportableItemIds(): Promise<string[]> {
  const db = await getDb();
  const rows = await db.select<Array<{ id: string }>>(
    `SELECT fi.id FROM feed_items fi
     LEFT JOIN item_states ist ON ist.item_id = fi.id
     WHERE ist.is_starred = 1
        OR EXISTS (SELECT 1 FROM highlights h WHERE h.item_id = fi.id)`,
  );
  return rows.map((r) => r.id);
}

/** All saved items (starred feed items + external saves), most recently saved first. */
export async function getSavedItems(): Promise<TimelineItem[]> {
  const db = await getDb();
  const rows = await db.select<
    Array<{
      id: string;
      title: string | null;
      link: string | null;
      content: string | null;
      published_at: string | null;
      feed_id: string;
      author: string | null;
      thumbnail_url: string | null;
      feed_title: string | null;
      is_read: number;
      is_saved: number;
      is_starred: number;
      read_progress: number;
      tags: string | null;
    }>
  >(
    `SELECT
       fi.id, fi.title, fi.link, fi.content, fi.published_at,
       fi.feed_id, fi.author, fi.thumbnail_url,
       CASE WHEN fi.feed_id = $1 THEN NULL ELSE f.title END AS feed_title,
       COALESCE(ist.is_read,    0) AS is_read,
       COALESCE(ist.is_saved,   0) AS is_saved,
       COALESCE(ist.is_starred, 0) AS is_starred,
       COALESCE(ist.read_progress, 0) AS read_progress,
       GROUP_CONCAT(t.name, char(31)) AS tags
     FROM feed_items fi
     JOIN feeds f ON f.id = fi.feed_id
     JOIN item_states ist ON ist.item_id = fi.id
     LEFT JOIN item_tags it ON it.item_id = fi.id
     LEFT JOIN tags t ON t.id = it.tag_id
     WHERE ist.is_starred = 1
     GROUP BY fi.id
     ORDER BY ist.updated_at DESC`,
    [SAVED_FEED_ID],
  );
  return rows.map((r) => ({
    ...r,
    is_read: r.is_read === 1,
    is_saved: r.is_saved === 1,
    is_starred: r.is_starred === 1,
    tags: r.tags ? r.tags.split(String.fromCharCode(31)) : [],
  }));
}
