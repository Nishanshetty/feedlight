//! Read-only queries over the Feedlight database.
//!
//! Every query here only reads. The connection is also opened read-only
//! (see [`open`]), so a mistake can't change the user's library.
//!
//! Only feed articles are shared. Pages and PDFs the user opened with ⌘L live
//! in the reserved `__saved__` feed and are left out of every query
//! ([`FEED_ARTICLE_SQL`]): they can be personal files.
//!
//! Two app conventions shape these queries:
//! - "Saved" in the app is `item_states.is_starred`; the `is_saved` column is
//!   never written.
//! - Following two feeds that carry the same posts gives one article per feed.
//!   Lists show each link once, with read/saved state merged across the copies.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use sqlx::sqlite::{SqliteConnectOptions, SqliteConnection, SqliteRow};
use sqlx::{ConnectOptions, Row};

use crate::text::{html_to_text, truncate, window};

/// Lowest migration version whose tables these queries read (006 added tags).
const REQUIRED_SCHEMA_VERSION: i64 = 6;
const SNIPPET_CHARS: usize = 280;
pub const DEFAULT_LIMIT: u32 = 20;
pub const MAX_LIMIT: u32 = 100;
pub const DEFAULT_ARTICLE_CHARS: u32 = 20_000;
pub const MIN_ARTICLE_CHARS: u32 = 500;
pub const MAX_ARTICLE_CHARS: u32 = 100_000;

/// SQL test (on `feed_items i`) for "this came from a feed": everything except
/// the app's reserved `__saved__` feed (src/lib/db.ts SAVED_FEED_ID).
const FEED_ARTICLE_SQL: &str = "i.feed_id <> '__saved__'";

/// Opens the database read-only and checks the app has created the tables we read.
pub async fn open(db_path: &Path) -> Result<SqliteConnection, String> {
    if !db_path.exists() {
        return Err(
            "Feedlight's library wasn't found. Open Feedlight once so it can create it.".into(),
        );
    }
    let mut conn = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .busy_timeout(Duration::from_secs(5))
        .connect()
        .await
        .map_err(|e| format!("Couldn't open Feedlight's library: {e}"))?;
    check_schema(&mut conn).await?;
    Ok(conn)
}

async fn check_schema(conn: &mut SqliteConnection) -> Result<(), String> {
    let version: Option<i64> =
        sqlx::query("SELECT MAX(version) AS v FROM _sqlx_migrations WHERE success = 1")
            .fetch_one(&mut *conn)
            .await
            .ok()
            .and_then(|r| r.try_get("v").ok());
    match version {
        Some(v) if v >= REQUIRED_SCHEMA_VERSION => Ok(()),
        _ => Err("Feedlight's library needs updating. Open Feedlight once, then try again.".into()),
    }
}

// ─── Shapes returned to the assistant ────────────────────────────────────────

/// One page of a list. `next_offset` is set when more results exist.
#[derive(Debug, Serialize, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub has_more: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset: Option<u32>,
}

impl<T> Page<T> {
    /// Builds a page from up to `limit + 1` fetched rows.
    fn from_rows(mut items: Vec<T>, limit: u32, offset: u32) -> Self {
        let has_more = items.len() > limit as usize;
        items.truncate(limit as usize);
        let next_offset = has_more.then(|| offset + limit);
        Self {
            items,
            has_more,
            next_offset,
        }
    }
}

#[derive(Debug, Serialize, PartialEq)]
pub struct FeedInfo {
    pub id: String,
    pub title: String,
    pub url: String,
    pub site_url: Option<String>,
    pub folder: Option<String>,
    /// Counted per feed: a post this feed shares with another counts in both.
    pub unread_count: i64,
    /// Ids of followed feeds that carry some of the same posts.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub overlaps_with: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_error: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ArticleSummary {
    pub id: String,
    pub title: Option<String>,
    pub feed: Option<String>,
    pub feed_id: String,
    pub link: Option<String>,
    pub published_at: String,
    pub is_read: bool,
    pub is_saved: bool,
    pub snippet: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Article {
    pub id: String,
    pub title: Option<String>,
    pub feed: Option<String>,
    pub feed_id: String,
    pub author: Option<String>,
    pub link: Option<String>,
    pub published_at: String,
    pub is_read: bool,
    pub is_saved: bool,
    pub tags: Vec<String>,
    /// `true` when Feedlight only has what the feed itself sent (often a
    /// summary). Full text is kept for articles the user saved or highlighted.
    pub summary_only: bool,
    /// Length of the whole text in characters.
    pub total_chars: usize,
    /// Set when more text follows: pass it as `offset_chars` to read on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_offset_chars: Option<u32>,
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub takeaways: Option<Vec<String>>,
    /// Oldest first: the order the user made them.
    pub highlights: Vec<ArticleHighlight>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ArticleHighlight {
    pub quote: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Highlight {
    pub quote: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    pub created_at: String,
    pub article_id: String,
    pub article_title: Option<String>,
    pub article_link: Option<String>,
    pub feed: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct TagInfo {
    pub name: String,
    /// Other spellings merged into this tag (case, hyphens, underscores, spaces).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<String>,
    pub article_count: usize,
}

// ─── Filters and validation ──────────────────────────────────────────────────

#[derive(Debug, Default, Clone)]
pub struct ArticleFilter {
    /// Words that must all appear in the title or text.
    pub query: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    /// Feed id, or part of a feed's title.
    pub feed: Option<String>,
    pub tag: Option<String>,
    pub saved: bool,
    pub unread_only: bool,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

#[derive(Debug, Default, Clone)]
pub struct HighlightFilter {
    pub since: Option<String>,
    pub tag: Option<String>,
    pub article_id: Option<String>,
    pub query: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}

fn check_limit(limit: Option<u32>) -> Result<u32, String> {
    match limit {
        None => Ok(DEFAULT_LIMIT),
        Some(n) if (1..=MAX_LIMIT).contains(&n) => Ok(n),
        Some(n) => Err(format!(
            "'limit' must be between 1 and {MAX_LIMIT} (got {n}). Use 'offset' to page through more."
        )),
    }
}

/// Accepts `YYYY-MM-DD` or a full RFC 3339 timestamp. Stored dates are RFC 3339
/// strings, so comparing the strings orders them correctly.
pub fn validate_date(field: &str, value: &str) -> Result<String, String> {
    let v = value.trim();
    let b = v.as_bytes();
    let ok = b.len() >= 10
        && b[..4].iter().all(u8::is_ascii_digit)
        && b[4] == b'-'
        && b[5..7].iter().all(u8::is_ascii_digit)
        && b[7] == b'-'
        && b[8..10].iter().all(u8::is_ascii_digit);
    if ok {
        Ok(v.to_string())
    } else {
        Err(format!(
            "'{field}' must be a date like 2026-11-30 or 2026-11-30T08:00:00Z"
        ))
    }
}

fn check_range(since: Option<&str>, until: Option<&str>) -> Result<(), String> {
    if let (Some(s), Some(u)) = (since, until) {
        if s >= u {
            return Err(format!("'since' ({s}) must be earlier than 'until' ({u})."));
        }
    }
    Ok(())
}

/// Search words, or an error when the query has none.
fn query_terms(query: &str) -> Result<Vec<String>, String> {
    let terms: Vec<String> = query.split_whitespace().map(like_pattern).collect();
    if terms.is_empty() {
        Err("'query' can't be empty. Use get_recent to list articles without searching.".into())
    } else {
        Ok(terms)
    }
}

/// Escapes `%`, `_` and `\` for a `LIKE ... ESCAPE '\'` pattern.
fn like_pattern(term: &str) -> String {
    let mut out = String::with_capacity(term.len() + 2);
    out.push('%');
    for c in term.chars() {
        if matches!(c, '%' | '_' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('%');
    out
}

/// The key tag spellings are merged on: lowercase, with hyphens, underscores
/// and runs of spaces treated alike ("Machine-Learning" = "machine learning").
pub fn fold_tag(name: &str) -> String {
    name.to_lowercase()
        .replace(['-', '_'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Only web links pass through, so a local path can never leak even if one
/// ends up on a feed article.
fn web_link(link: Option<String>) -> Option<String> {
    link.filter(|l| l.starts_with("http://") || l.starts_with("https://"))
}

/// "https://www.example.com/feed" → "example.com", for feeds with no title.
fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

// ─── Shared SQL pieces ───────────────────────────────────────────────────────

/// Collects bind values alongside the SQL text they belong to.
#[derive(Default)]
struct Sql {
    text: String,
    binds: Vec<String>,
}

impl Sql {
    fn push(&mut self, text: &str) {
        self.text.push_str(text);
    }

    fn bind(&mut self, value: impl Into<String>) {
        self.binds.push(value.into());
    }

    fn placeholders(n: usize) -> String {
        vec!["?"; n].join(", ")
    }

    async fn fetch_all(&self, conn: &mut SqliteConnection) -> Result<Vec<SqliteRow>, String> {
        let mut query = sqlx::query(&self.text);
        for b in &self.binds {
            query = query.bind(b);
        }
        query.fetch_all(conn).await.map_err(db_err)
    }
}

/// Ids of the tags matching `name` after folding, or an error when none do.
async fn tag_ids(conn: &mut SqliteConnection, name: &str) -> Result<Vec<String>, String> {
    let want = fold_tag(name);
    let ids: Vec<String> = sqlx::query("SELECT id, name FROM tags")
        .fetch_all(conn)
        .await
        .map_err(db_err)?
        .into_iter()
        .filter(|r| fold_tag(&r.get::<String, _>("name")) == want)
        .map(|r| r.get("id"))
        .collect();
    if ids.is_empty() {
        Err(format!(
            "No tag matching '{name}'. Use list_tags to see the user's tags."
        ))
    } else {
        Ok(ids)
    }
}

/// Ids of the subscribed feeds matching `feed` by id or by part of the title.
async fn feed_ids(conn: &mut SqliteConnection, feed: &str) -> Result<Vec<String>, String> {
    let ids: Vec<String> = sqlx::query(
        "SELECT f.id FROM feeds f JOIN subscriptions s ON s.feed_id = f.id
          WHERE f.id = ? OR f.title LIKE ? ESCAPE '\\'",
    )
    .bind(feed)
    .bind(like_pattern(feed))
    .fetch_all(conn)
    .await
    .map_err(db_err)?
    .into_iter()
    .map(|r| r.get("id"))
    .collect();
    if ids.is_empty() {
        Err(format!(
            "No feed matching '{feed}'. Use list_feeds to see the user's feeds."
        ))
    } else {
        Ok(ids)
    }
}

// ─── Queries ─────────────────────────────────────────────────────────────────

pub async fn list_feeds(conn: &mut SqliteConnection) -> Result<Vec<FeedInfo>, String> {
    let rows = sqlx::query(
        "SELECT f.id, f.title, f.url, f.site_url, s.folder, f.last_error,
                (SELECT COUNT(*) FROM feed_items i
                   LEFT JOIN item_states st ON st.item_id = i.id
                  WHERE i.feed_id = f.id AND COALESCE(st.is_read, 0) = 0) AS unread
           FROM feeds f
           JOIN subscriptions s ON s.feed_id = f.id
          ORDER BY s.folder IS NULL, LOWER(s.folder),
                   LOWER(COALESCE(NULLIF(TRIM(f.title), ''), f.url))",
    )
    .fetch_all(&mut *conn)
    .await
    .map_err(db_err)?;

    // Feeds that share at least one link, as feed id → the other feed ids.
    let mut overlaps: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    let shared = sqlx::query(
        "SELECT GROUP_CONCAT(DISTINCT i.feed_id) AS feeds
           FROM feed_items i
           JOIN subscriptions s ON s.feed_id = i.feed_id
          WHERE i.link IS NOT NULL AND TRIM(i.link) <> ''
          GROUP BY i.link
         HAVING COUNT(DISTINCT i.feed_id) > 1",
    )
    .fetch_all(conn)
    .await
    .map_err(db_err)?;
    for r in shared {
        let feeds: String = r.get("feeds");
        let feeds: Vec<&str> = feeds.split(',').collect();
        for a in &feeds {
            let others = overlaps.entry(a.to_string()).or_default();
            others.extend(feeds.iter().filter(|b| *b != a).map(|b| b.to_string()));
        }
    }

    Ok(rows
        .into_iter()
        .map(|r| {
            let url: String = r.get("url");
            let site: Option<String> = r.get("site_url");
            let title = r
                .get::<Option<String>, _>("title")
                .filter(|t| !t.trim().is_empty())
                .unwrap_or_else(|| host_of(site.as_deref().unwrap_or(&url)));
            let id: String = r.get("id");
            FeedInfo {
                overlaps_with: overlaps.remove(&id).map(Vec::from_iter).unwrap_or_default(),
                id,
                title,
                url,
                site_url: site,
                folder: r.get("folder"),
                unread_count: r.get("unread"),
                last_error: r.get("last_error"),
            }
        })
        .collect())
}

pub async fn list_articles(
    conn: &mut SqliteConnection,
    filter: &ArticleFilter,
) -> Result<Page<ArticleSummary>, String> {
    let limit = check_limit(filter.limit)?;
    let offset = filter.offset.unwrap_or(0);
    let since = filter
        .since
        .as_deref()
        .map(|s| validate_date("since", s))
        .transpose()?;
    let until = filter
        .until
        .as_deref()
        .map(|s| validate_date("until", s))
        .transpose()?;
    check_range(since.as_deref(), until.as_deref())?;
    let terms = filter.query.as_deref().map(query_terms).transpose()?;
    let feeds = match filter.feed.as_deref() {
        Some(f) => Some(feed_ids(conn, f).await?),
        None => None,
    };
    let tags = match filter.tag.as_deref() {
        Some(t) => Some(tag_ids(conn, t).await?),
        None => None,
    };

    // 1. Articles whose content matches, from followed feeds plus anything saved.
    let mut sql = Sql::default();
    sql.push(
        "WITH matched AS (
           SELECT i.id, i.feed_id, i.title, i.link, i.content,
                  COALESCE(i.published_at, i.created_at) AS ts,
                  f.title AS feed_title,
                  COALESCE(st.is_read, 0)    AS r,
                  COALESCE(st.is_starred, 0) AS s,
                  COALESCE(NULLIF(TRIM(i.link), ''), i.id) AS k,
                  sub.created_at AS followed_at,
                  i.created_at AS fetched_at
             FROM feed_items i
             JOIN feeds f ON f.id = i.feed_id
             LEFT JOIN subscriptions sub ON sub.feed_id = f.id
             LEFT JOIN item_states st ON st.item_id = i.id
             LEFT JOIN item_content c ON c.item_id = i.id
            WHERE (sub.feed_id IS NOT NULL OR st.is_starred = 1)",
    );
    sql.push(&format!(" AND {FEED_ARTICLE_SQL}"));
    for term in terms.unwrap_or_default() {
        sql.push(
            " AND (i.title LIKE ? ESCAPE '\\' OR i.content LIKE ? ESCAPE '\\'
                   OR c.content_json LIKE ? ESCAPE '\\')",
        );
        sql.bind(term.clone());
        sql.bind(term.clone());
        sql.bind(term);
    }
    if let Some(since) = since {
        sql.push(" AND COALESCE(i.published_at, i.created_at) >= ?");
        sql.bind(since);
    }
    if let Some(until) = until {
        sql.push(" AND COALESCE(i.published_at, i.created_at) < ?");
        sql.bind(until);
    }
    if let Some(ids) = feeds {
        sql.push(&format!(
            " AND i.feed_id IN ({})",
            Sql::placeholders(ids.len())
        ));
        ids.into_iter().for_each(|id| sql.bind(id));
    }
    if let Some(ids) = tags {
        sql.push(&format!(
            " AND EXISTS (SELECT 1 FROM item_tags it
                           WHERE it.item_id = i.id AND it.tag_id IN ({}))",
            Sql::placeholders(ids.len())
        ));
        ids.into_iter().for_each(|id| sql.bind(id));
    }
    // 2. One row per link, read/saved merged across copies. Keep the copy
    //    carrying the user's state; otherwise the one from the feed they
    //    followed first, then the one fetched first, so the same feed wins
    //    every time. Future write tools should update every copy.
    sql.push(
        "),
         ranked AS (
           SELECT *,
                  ROW_NUMBER() OVER (PARTITION BY k ORDER BY s DESC, r DESC,
                                       followed_at IS NULL, followed_at, fetched_at, id) AS rn,
                  MAX(r) OVER (PARTITION BY k) AS any_read,
                  MAX(s) OVER (PARTITION BY k) AS any_saved
             FROM matched
         )
         SELECT id, feed_id, title, link, content, ts, feed_title, any_read, any_saved
           FROM ranked
          WHERE rn = 1",
    );
    if filter.saved {
        sql.push(" AND any_saved = 1");
    }
    if filter.unread_only {
        sql.push(" AND any_read = 0");
    }
    // Both are validated integers, so inlining them is safe.
    sql.push(&format!(
        " ORDER BY ts DESC, id LIMIT {} OFFSET {offset}",
        limit + 1
    ));

    let rows = sql.fetch_all(conn).await?;
    let items = rows
        .into_iter()
        .map(|r| {
            let content: Option<String> = r.get("content");
            let text = html_to_text(content.as_deref().unwrap_or(""));
            ArticleSummary {
                id: r.get("id"),
                title: r.get("title"),
                feed: r.get("feed_title"),
                feed_id: r.get("feed_id"),
                link: web_link(r.get("link")),
                published_at: r.get("ts"),
                is_read: r.get::<i64, _>("any_read") != 0,
                is_saved: r.get::<i64, _>("any_saved") != 0,
                snippet: truncate(&text, SNIPPET_CHARS).0,
            }
        })
        .collect();
    Ok(Page::from_rows(items, limit, offset))
}

pub async fn get_article(
    conn: &mut SqliteConnection,
    id: &str,
    max_chars: Option<u32>,
    offset_chars: Option<u32>,
) -> Result<Article, String> {
    let max = match max_chars {
        None => DEFAULT_ARTICLE_CHARS,
        Some(n) if (MIN_ARTICLE_CHARS..=MAX_ARTICLE_CHARS).contains(&n) => n,
        Some(n) => {
            return Err(format!(
                "'max_chars' must be between {MIN_ARTICLE_CHARS} and {MAX_ARTICLE_CHARS} \
                 (got {n}). Use 'offset_chars' to read long articles in parts."
            ))
        }
    };
    let row = sqlx::query(
        "SELECT i.id, i.feed_id, i.title, i.link, i.content, i.author,
                COALESCE(i.published_at, i.created_at) AS ts,
                f.title AS feed_title,
                COALESCE(st.is_read, 0)    AS is_read,
                COALESCE(st.is_starred, 0) AS is_saved,
                c.content_json, t.takeaways_json
           FROM feed_items i
           JOIN feeds f ON f.id = i.feed_id
           LEFT JOIN item_states st ON st.item_id = i.id
           LEFT JOIN item_content c ON c.item_id = i.id
           LEFT JOIN item_takeaways t ON t.item_id = i.id
          WHERE i.id = ? AND i.feed_id <> '__saved__'",
    )
    .bind(id)
    .fetch_optional(&mut *conn)
    .await
    .map_err(db_err)?
    .ok_or_else(|| format!("No article with id '{id}'."))?;

    // Prefer the archived full text; fall back to what the feed sent.
    let archived: Option<String> = row
        .get::<Option<String>, _>("content_json")
        .and_then(|j| serde_json::from_str::<serde_json::Value>(&j).ok())
        .and_then(|v| v.get("content").and_then(|c| c.as_str()).map(String::from));
    let summary_only = archived.is_none();
    let html = archived.or_else(|| row.get("content")).unwrap_or_default();
    let full = html_to_text(&html);
    let total_chars = full.chars().count();
    let offset = offset_chars.unwrap_or(0) as usize;
    if offset > 0 && offset >= total_chars {
        return Err(format!(
            "'offset_chars' ({offset}) is past the end of the article ({total_chars} characters)."
        ));
    }
    let (text, next) = window(&full, offset, max as usize);
    let next_offset_chars = next.map(|n| n as u32);

    let takeaways = row
        .get::<Option<String>, _>("takeaways_json")
        .and_then(|j| serde_json::from_str::<Vec<String>>(&j).ok());

    let tags = sqlx::query(
        "SELECT t.name FROM item_tags it JOIN tags t ON t.id = it.tag_id
          WHERE it.item_id = ? ORDER BY LOWER(t.name)",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_err)?
    .into_iter()
    .map(|r| r.get("name"))
    .collect();

    let highlights = sqlx::query(
        "SELECT quote, note, created_at FROM highlights
          WHERE item_id = ? ORDER BY created_at, id",
    )
    .bind(id)
    .fetch_all(&mut *conn)
    .await
    .map_err(db_err)?
    .into_iter()
    .map(|r| ArticleHighlight {
        quote: r.get("quote"),
        note: non_empty(r.get("note")),
        created_at: r.get("created_at"),
    })
    .collect();

    Ok(Article {
        id: row.get("id"),
        title: row.get("title"),
        feed: row.get("feed_title"),
        feed_id: row.get("feed_id"),
        author: row.get("author"),
        link: web_link(row.get("link")),
        published_at: row.get("ts"),
        is_read: row.get::<i64, _>("is_read") != 0,
        is_saved: row.get::<i64, _>("is_saved") != 0,
        tags,
        summary_only,
        total_chars,
        next_offset_chars,
        text,
        takeaways,
        highlights,
    })
}

pub async fn list_highlights(
    conn: &mut SqliteConnection,
    filter: &HighlightFilter,
) -> Result<Page<Highlight>, String> {
    let limit = check_limit(filter.limit)?;
    let offset = filter.offset.unwrap_or(0);
    let since = filter
        .since
        .as_deref()
        .map(|s| validate_date("since", s))
        .transpose()?;
    let terms = filter.query.as_deref().map(query_terms).transpose()?;
    let tags = match filter.tag.as_deref() {
        Some(t) => Some(tag_ids(conn, t).await?),
        None => None,
    };
    if let Some(article) = filter.article_id.as_deref() {
        let exists =
            sqlx::query("SELECT 1 FROM feed_items WHERE id = ? AND feed_id <> '__saved__'")
                .bind(article)
                .fetch_optional(&mut *conn)
                .await
                .map_err(db_err)?
                .is_some();
        if !exists {
            return Err(format!("No article with id '{article}'."));
        }
    }

    let mut sql = Sql::default();
    sql.push(
        "SELECT h.quote, h.note, h.created_at, i.id AS item_id, i.title, i.link,
                i.feed_id, f.title AS feed_title
           FROM highlights h
           JOIN feed_items i ON i.id = h.item_id
           JOIN feeds f ON f.id = i.feed_id
          WHERE 1 = 1",
    );
    sql.push(&format!(" AND {FEED_ARTICLE_SQL}"));
    if let Some(since) = since {
        sql.push(" AND h.created_at >= ?");
        sql.bind(since);
    }
    if let Some(ids) = tags {
        sql.push(&format!(
            " AND EXISTS (SELECT 1 FROM item_tags it
                           WHERE it.item_id = i.id AND it.tag_id IN ({}))",
            Sql::placeholders(ids.len())
        ));
        ids.into_iter().for_each(|id| sql.bind(id));
    }
    if let Some(article) = filter.article_id.as_deref() {
        sql.push(" AND h.item_id = ?");
        sql.bind(article);
    }
    for term in terms.unwrap_or_default() {
        sql.push(
            " AND (h.quote LIKE ? ESCAPE '\\' OR h.note LIKE ? ESCAPE '\\'
                   OR i.title LIKE ? ESCAPE '\\')",
        );
        sql.bind(term.clone());
        sql.bind(term.clone());
        sql.bind(term);
    }
    sql.push(&format!(
        " ORDER BY h.created_at DESC, h.id LIMIT {} OFFSET {offset}",
        limit + 1
    ));

    let items = sql
        .fetch_all(conn)
        .await?
        .into_iter()
        .map(|r| Highlight {
            quote: r.get("quote"),
            note: non_empty(r.get("note")),
            created_at: r.get("created_at"),
            article_id: r.get("item_id"),
            article_title: r.get("title"),
            article_link: web_link(r.get("link")),
            feed: r.get("feed_title"),
        })
        .collect();
    Ok(Page::from_rows(items, limit, offset))
}

/// Tags with spellings merged (see [`fold_tag`]). The most-used spelling names
/// the group; `article_count` counts each article once.
pub async fn list_tags(
    conn: &mut SqliteConnection,
    include_empty: bool,
) -> Result<Vec<TagInfo>, String> {
    // Articles in the __saved__ feed don't count towards a tag.
    let rows = sqlx::query(&format!(
        "SELECT t.name, it.item_id FROM tags t
           LEFT JOIN item_tags it ON it.tag_id = t.id
                AND it.item_id IN (SELECT i.id FROM feed_items i WHERE {FEED_ARTICLE_SQL})"
    ))
    .fetch_all(conn)
    .await
    .map_err(db_err)?;

    // folded key → (spelling → its articles), and all articles in the group.
    type Group = (BTreeMap<String, HashSet<String>>, HashSet<String>);
    let mut groups: BTreeMap<String, Group> = BTreeMap::new();
    for r in rows {
        let name: String = r.get("name");
        let item: Option<String> = r.get("item_id");
        let (spellings, items) = groups.entry(fold_tag(&name)).or_default();
        let mine = spellings.entry(name).or_default();
        if let Some(item) = item {
            mine.insert(item.clone());
            items.insert(item);
        }
    }

    let mut tags: Vec<TagInfo> = groups
        .into_values()
        .filter(|(_, items)| include_empty || !items.is_empty())
        .map(|(spellings, items)| {
            // Most-used spelling first; ties keep BTreeMap (alphabetical) order.
            let mut names: Vec<(String, usize)> =
                spellings.into_iter().map(|(n, s)| (n, s.len())).collect();
            names.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
            let mut names = names.into_iter().map(|(n, _)| n);
            TagInfo {
                name: names.next().unwrap_or_default(),
                variants: names.collect(),
                article_count: items.len(),
            }
        })
        .collect();
    tags.sort_by_key(|t| t.name.to_lowercase());
    Ok(tags)
}

fn non_empty(s: Option<String>) -> Option<String> {
    s.filter(|s| !s.trim().is_empty())
}

fn db_err(e: sqlx::Error) -> String {
    format!("Couldn't read Feedlight's library: {e}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use sqlx::Connection;

    /// An in-memory database built from the app's real migrations, so a schema
    /// change that breaks these queries fails here.
    async fn library() -> SqliteConnection {
        let mut conn = SqliteConnection::connect("sqlite::memory:").await.unwrap();
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../migrations");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "sql"))
            .collect();
        files.sort();
        assert!(!files.is_empty(), "no migrations in {}", dir.display());
        for f in files {
            let sql = std::fs::read_to_string(&f).unwrap();
            sqlx::raw_sql(&sql).execute(&mut conn).await.unwrap();
        }
        // w1 and p1 are a web page and a PDF opened with ⌘L: never shared.
        sqlx::raw_sql(
            "INSERT INTO feeds (id, url, title) VALUES
               ('f1', 'https://a.example/feed', 'Alpha Blog'),
               ('f2', 'https://b.example/feed', 'Beta News'),
               ('f3', 'https://gone.example/feed', 'Unsubscribed'),
               ('f4', 'https://www.untitled.example/rss', ''),
               ('__saved__', 'feedlight://saved', 'Saved');
             INSERT INTO subscriptions (id, feed_id, folder, created_at) VALUES
               ('s1', 'f1', 'Tech', '2026-01-01T00:00:00Z'),
               ('s2', 'f2', NULL,   '2026-02-01T00:00:00Z'),
               ('s4', 'f4', NULL,   '2026-03-01T00:00:00Z');
             INSERT INTO feed_items (id, feed_id, guid, title, link, content, published_at) VALUES
               ('a1', 'f1', 'g1', 'Postgres indexing tips', 'https://a.example/1',
                '<p>B-tree <b>indexes</b> explained.</p>', '2026-11-20T10:00:00Z'),
               ('a2', 'f1', 'g2', 'Rust 2.0 released', 'https://a.example/2',
                '<p>Big release.</p>', '2026-11-28T09:00:00Z'),
               ('a3', 'f2', 'g3', '100% coverage myths', 'https://b.example/3',
                '<p>Summary only.</p>', '2026-12-01T08:00:00Z'),
               ('a6', 'f2', 'g6', 'Postgres indexing tips', 'https://a.example/1',
                '<p>Same post, other feed.</p>', '2026-11-21T10:00:00Z'),
               ('a4', 'f3', 'g4', 'Old starred thing', NULL, NULL, '2025-01-01T00:00:00Z'),
               ('a5', 'f3', 'g5', 'Old unstarred thing', NULL, NULL, '2025-01-02T00:00:00Z'),
               ('w1', '__saved__', 'https://web.example/post', 'A saved web page',
                'https://web.example/post', '<p>Postgres page</p>', '2026-11-10T00:00:00Z'),
               ('p1', '__saved__', '/Users/me/Downloads/Paper.pdf', 'A saved PDF',
                '/Users/me/Downloads/Paper.pdf', '<p>Postgres paper</p>', '2026-11-05T00:00:00Z');
             INSERT INTO item_states (item_id, is_read, is_starred) VALUES
               ('a1', 1, 1), ('a4', 1, 1), ('w1', 0, 1), ('p1', 0, 1);
             INSERT INTO item_content (item_id, content_json) VALUES
               ('a1', '{\"title\":\"Postgres indexing tips\",\"content\":\"<p>Full archived text about GIN indexes.</p>\"}');
             INSERT INTO item_takeaways (item_id, takeaways_json, model) VALUES
               ('a1', '[\"Use B-tree by default\",\"GIN for arrays\"]', 'llama3');
             INSERT INTO tags (id, name, name_norm) VALUES
               ('t1', 'Databases', 'databases'),
               ('t2', 'Machine Learning', 'machine learning'),
               ('t3', 'machine-learning', 'machine-learning'),
               ('t4', 'Unused', 'unused'),
               ('t5', 'Personal', 'personal');
             INSERT INTO item_tags (item_id, tag_id) VALUES
               ('a1', 't1'), ('a1', 't2'), ('a2', 't3'), ('p1', 't1'), ('p1', 't5');
             INSERT INTO highlights (id, item_id, quote, note, created_at) VALUES
               ('h1', 'a1', 'GIN indexes', 'check this', '2026-11-21T00:00:00Z'),
               ('h2', 'a2', 'Big release', '', '2026-11-29T00:00:00Z'),
               ('h3', 'p1', 'Paying hurts', 'private', '2026-11-30T00:00:00Z'),
               ('h4', 'w1', 'A web quote', NULL, '2026-12-01T00:00:00Z');",
        )
        .execute(&mut conn)
        .await
        .unwrap();
        conn
    }

    fn ids(page: &Page<ArticleSummary>) -> Vec<&str> {
        page.items.iter().map(|a| a.id.as_str()).collect()
    }

    async fn articles(db: &mut SqliteConnection, filter: ArticleFilter) -> Page<ArticleSummary> {
        list_articles(db, &filter).await.unwrap()
    }

    #[tokio::test]
    async fn pages_and_pdfs_opened_directly_are_never_shared() {
        let mut db = library().await;
        let filters = [
            ArticleFilter::default(),
            ArticleFilter {
                saved: true,
                ..Default::default()
            },
            ArticleFilter {
                unread_only: true,
                ..Default::default()
            },
            ArticleFilter {
                query: Some("postgres".into()),
                ..Default::default()
            },
            ArticleFilter {
                tag: Some("databases".into()),
                ..Default::default()
            },
        ];
        for filter in filters {
            let page = articles(&mut db, filter.clone()).await;
            assert!(
                page.items.iter().all(|a| a.id != "w1" && a.id != "p1"),
                "{filter:?} → {:?}",
                ids(&page)
            );
        }
        for id in ["w1", "p1"] {
            let err = get_article(&mut db, id, None, None).await.unwrap_err();
            assert_eq!(err, format!("No article with id '{id}'."));
            let in_it = HighlightFilter {
                article_id: Some(id.into()),
                ..Default::default()
            };
            assert!(list_highlights(&mut db, &in_it).await.is_err());
        }
        let hl = list_highlights(&mut db, &HighlightFilter::default())
            .await
            .unwrap();
        assert!(hl
            .items
            .iter()
            .all(|h| h.article_id != "w1" && h.article_id != "p1"));
        // Tags used only by the PDF don't show; shared tags don't count it.
        let tags = list_tags(&mut db, false).await.unwrap();
        assert!(tags.iter().all(|t| t.name != "Personal"));
        assert_eq!(tags[0].name, "Databases");
        assert_eq!(tags[0].article_count, 1);
        // The PDF's tag isn't a way in either.
        let personal = ArticleFilter {
            tag: Some("personal".into()),
            ..Default::default()
        };
        assert!(articles(&mut db, personal).await.items.is_empty());
    }

    #[tokio::test]
    async fn lists_subscribed_feeds_and_names_untitled_ones() {
        let mut db = library().await;
        let feeds = list_feeds(&mut db).await.unwrap();
        let summary: Vec<_> = feeds
            .iter()
            .map(|f| (f.id.as_str(), f.title.as_str(), f.unread_count))
            .collect();
        // Unread counts stay per feed: a6 is unread in Beta News.
        assert_eq!(
            summary,
            [
                ("f1", "Alpha Blog", 1),
                ("f2", "Beta News", 2),
                ("f4", "untitled.example", 0)
            ]
        );
        // a1 and a6 share a link, so the two feeds are marked as overlapping.
        let overlaps: Vec<_> = feeds.iter().map(|f| f.overlaps_with.clone()).collect();
        assert_eq!(
            overlaps,
            [vec!["f2".to_string()], vec!["f1".into()], vec![]]
        );
    }

    #[tokio::test]
    async fn recent_skips_unfollowed_feeds_but_keeps_saved_articles_from_them() {
        let mut db = library().await;
        let page = articles(&mut db, ArticleFilter::default()).await;
        // a6 repeats a1's link; a5 is from an unfollowed feed and not saved.
        assert_eq!(ids(&page), ["a3", "a2", "a1", "a4"]);
        assert!(!page.has_more);
        assert_eq!(page.items[2].snippet, "B-tree indexes explained.");
    }

    #[tokio::test]
    async fn same_link_in_two_feeds_appears_once_with_merged_state() {
        let mut db = library().await;
        let page = articles(&mut db, ArticleFilter::default()).await;
        let a1 = page.items.iter().find(|a| a.id == "a1").unwrap();
        assert!(a1.is_read && a1.is_saved);
        assert_eq!(a1.feed_id, "f1");

        // Read in one feed means read: a6 doesn't come back as unread.
        let unread = articles(
            &mut db,
            ArticleFilter {
                unread_only: true,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ids(&unread), ["a3", "a2"]);

        // Restricting to one feed shows that feed's copy.
        let beta = articles(
            &mut db,
            ArticleFilter {
                feed: Some("beta".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ids(&beta), ["a3", "a6"]);
    }

    #[tokio::test]
    async fn the_feed_followed_first_supplies_the_kept_copy() {
        let mut db = library().await;
        // Neither copy has any state. The id and publish date both favour the
        // Beta News copy, but Alpha Blog was followed first.
        sqlx::raw_sql(
            "INSERT INTO feed_items (id, feed_id, guid, title, link, published_at, created_at) VALUES
               ('b0', 'f2', 'x1', 'Overlap post', 'https://shared.example/x', '2026-06-02T00:00:00Z', '2026-06-02T00:00:00Z'),
               ('z9', 'f1', 'x2', 'Overlap post', 'https://shared.example/x', '2026-06-01T00:00:00Z', '2026-06-03T00:00:00Z');",
        )
        .execute(&mut db)
        .await
        .unwrap();
        let page = articles(
            &mut db,
            ArticleFilter {
                query: Some("overlap".into()),
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ids(&page), ["z9"]);
    }

    #[tokio::test]
    async fn saved_means_starred() {
        let mut db = library().await;
        let page = articles(
            &mut db,
            ArticleFilter {
                saved: true,
                ..Default::default()
            },
        )
        .await;
        assert_eq!(ids(&page), ["a1", "a4"]);
    }

    #[tokio::test]
    async fn pages_through_results() {
        let mut db = library().await;
        let page = |offset| ArticleFilter {
            limit: Some(2),
            offset: Some(offset),
            ..Default::default()
        };
        let p1 = articles(&mut db, page(0)).await;
        assert_eq!(
            (ids(&p1), p1.has_more, p1.next_offset),
            (vec!["a3", "a2"], true, Some(2))
        );
        let p2 = articles(&mut db, page(2)).await;
        assert_eq!(
            (ids(&p2), p2.has_more, p2.next_offset),
            (vec!["a1", "a4"], false, None)
        );
    }

    #[tokio::test]
    async fn filters_combine() {
        let mut db = library().await;
        let cases = [
            (
                ArticleFilter {
                    since: Some("2026-11-25".into()),
                    ..Default::default()
                },
                vec!["a3", "a2"],
            ),
            (
                ArticleFilter {
                    until: Some("2026-11-08".into()),
                    ..Default::default()
                },
                vec!["a4"],
            ),
            (
                ArticleFilter {
                    feed: Some("f1".into()),
                    ..Default::default()
                },
                vec!["a2", "a1"],
            ),
            (
                ArticleFilter {
                    tag: Some(" Databases ".into()),
                    ..Default::default()
                },
                vec!["a1"],
            ),
            (
                ArticleFilter {
                    limit: Some(1),
                    ..Default::default()
                },
                vec!["a3"],
            ),
        ];
        for (filter, want) in cases {
            assert_eq!(
                ids(&articles(&mut db, filter.clone()).await),
                want,
                "{filter:?}"
            );
        }
    }

    #[tokio::test]
    async fn tag_filter_matches_every_spelling() {
        let mut db = library().await;
        for spelling in ["machine learning", "Machine-Learning", "MACHINE_learning"] {
            let page = articles(
                &mut db,
                ArticleFilter {
                    tag: Some(spelling.into()),
                    ..Default::default()
                },
            )
            .await;
            assert_eq!(ids(&page), ["a2", "a1"], "{spelling}");
        }
    }

    #[tokio::test]
    async fn search_matches_every_word_in_title_feed_text_or_archive() {
        let mut db = library().await;
        let search = |q: &str| ArticleFilter {
            query: Some(q.into()),
            ..Default::default()
        };
        // "GIN" only appears in the archived full text.
        assert_eq!(ids(&articles(&mut db, search("gin")).await), ["a1"]);
        assert!(articles(&mut db, search("postgres btree"))
            .await
            .items
            .is_empty());
        assert_eq!(
            ids(&articles(&mut db, search("postgres B-tree")).await),
            ["a1"]
        );
        // LIKE wildcards in the query are matched literally.
        assert_eq!(ids(&articles(&mut db, search("100%")).await), ["a3"]);
        assert!(articles(&mut db, search("_")).await.items.is_empty());
    }

    #[tokio::test]
    async fn rejects_bad_input_with_a_reason() {
        let mut db = library().await;
        let bad = [
            (
                ArticleFilter {
                    limit: Some(0),
                    ..Default::default()
                },
                "between 1 and 100",
            ),
            (
                ArticleFilter {
                    limit: Some(500),
                    ..Default::default()
                },
                "between 1 and 100",
            ),
            (
                ArticleFilter {
                    query: Some("   ".into()),
                    ..Default::default()
                },
                "can't be empty",
            ),
            (
                ArticleFilter {
                    since: Some("last week".into()),
                    ..Default::default()
                },
                "must be a date",
            ),
            (
                ArticleFilter {
                    since: Some("2026-12-01".into()),
                    until: Some("2026-11-01".into()),
                    ..Default::default()
                },
                "earlier than",
            ),
            (
                ArticleFilter {
                    feed: Some("nope".into()),
                    ..Default::default()
                },
                "No feed matching",
            ),
            (
                ArticleFilter {
                    tag: Some("nope".into()),
                    ..Default::default()
                },
                "No tag matching",
            ),
        ];
        for (filter, want) in bad {
            let err = list_articles(&mut db, &filter).await.unwrap_err();
            assert!(err.contains(want), "{filter:?} → {err}");
        }
    }

    #[tokio::test]
    async fn article_prefers_archived_text_and_includes_extras() {
        let mut db = library().await;
        let a = get_article(&mut db, "a1", None, None).await.unwrap();
        assert!(!a.summary_only);
        assert_eq!(a.text, "Full archived text about GIN indexes.");
        assert_eq!(a.tags, ["Databases", "Machine Learning"]);
        assert_eq!(
            a.takeaways.as_deref(),
            Some(&["Use B-tree by default".to_string(), "GIN for arrays".into()][..])
        );
        assert_eq!(a.highlights.len(), 1);
        assert_eq!(a.highlights[0].note.as_deref(), Some("check this"));
        assert!(a.is_saved && a.is_read);
        assert_eq!(a.next_offset_chars, None);

        let b = get_article(&mut db, "a3", None, None).await.unwrap();
        assert!(b.summary_only);
        assert_eq!(b.text, "Summary only.");
        assert!(b.takeaways.is_none());

        assert!(get_article(&mut db, "nope", None, None).await.is_err());
    }

    #[tokio::test]
    async fn long_articles_are_read_in_parts() {
        let mut db = library().await;
        let words: Vec<String> = (0..400).map(|n| format!("word{n:03}")).collect();
        sqlx::query(
            "INSERT INTO feed_items (id, feed_id, guid, title, content, published_at)
             VALUES ('long', 'f1', 'gl', 'Long read', ?, '2026-10-01T00:00:00Z')",
        )
        .bind(format!("<p>{}</p>", words.join(" ")))
        .execute(&mut db)
        .await
        .unwrap();

        let mut pieces = Vec::new();
        let mut offset = None;
        loop {
            let a = get_article(&mut db, "long", Some(500), offset)
                .await
                .unwrap();
            assert_eq!(a.total_chars, 400 * 8 - 1);
            assert!(a.text.chars().count() <= 500);
            pieces.push(a.text);
            match a.next_offset_chars {
                Some(next) => offset = Some(next),
                None => break,
            }
        }
        assert_eq!(pieces.len(), 7);
        assert_eq!(pieces.join(" "), words.join(" "), "no words lost or split");

        for bad in [499, 100_001, 4_000_000_000] {
            let err = get_article(&mut db, "long", Some(bad), None)
                .await
                .unwrap_err();
            assert!(err.contains("between 500 and 100000"), "{err}");
        }
        let past_end = get_article(&mut db, "long", None, Some(5000))
            .await
            .unwrap_err();
        assert!(past_end.contains("past the end"), "{past_end}");
    }

    #[tokio::test]
    async fn highlights_are_newest_first_and_filter() {
        let mut db = library().await;
        let all = list_highlights(&mut db, &HighlightFilter::default())
            .await
            .unwrap();
        let quotes: Vec<_> = all.items.iter().map(|h| h.quote.as_str()).collect();
        assert_eq!(quotes, ["Big release", "GIN indexes"]);
        assert_eq!(all.items[0].note, None, "empty note is omitted");
        assert_eq!(all.items[1].feed.as_deref(), Some("Alpha Blog"));
        assert_eq!(
            all.items[1].article_link.as_deref(),
            Some("https://a.example/1")
        );

        let tagged = list_highlights(
            &mut db,
            &HighlightFilter {
                tag: Some("machine-learning".into()),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(tagged.items.len(), 2);

        let paged = list_highlights(
            &mut db,
            &HighlightFilter {
                limit: Some(1),
                ..Default::default()
            },
        )
        .await
        .unwrap();
        assert_eq!(paged.items[0].quote, "Big release");
        assert_eq!(paged.next_offset, Some(1));

        let unknown = HighlightFilter {
            article_id: Some("nope".into()),
            ..Default::default()
        };
        assert!(list_highlights(&mut db, &unknown)
            .await
            .unwrap_err()
            .contains("No article"));
    }

    #[tokio::test]
    async fn tags_merge_spellings_and_hide_empty_ones() {
        let mut db = library().await;
        let tags = list_tags(&mut db, false).await.unwrap();
        assert_eq!(
            tags,
            [
                TagInfo {
                    name: "Databases".into(),
                    variants: vec![],
                    article_count: 1
                },
                TagInfo {
                    name: "Machine Learning".into(),
                    variants: vec!["machine-learning".into()],
                    article_count: 2
                },
            ]
        );
        let all = list_tags(&mut db, true).await.unwrap();
        let names: Vec<_> = all
            .iter()
            .map(|t| (t.name.as_str(), t.article_count))
            .collect();
        assert_eq!(
            names,
            [
                ("Databases", 1),
                ("Machine Learning", 2),
                ("Personal", 0),
                ("Unused", 0)
            ]
        );
    }

    #[test]
    fn helpers() {
        assert_eq!(fold_tag("  Apache-Kafka "), "apache kafka");
        assert_eq!(fold_tag("agentic_AI"), "agentic ai");
        assert_eq!(host_of("https://www.example.com/feed?x=1"), "example.com");
        assert_eq!(host_of("example.org"), "example.org");
        assert_eq!(web_link(Some("file:///Users/me/a.pdf".into())), None);
        assert_eq!(web_link(Some("/Users/me/a.pdf".into())), None);
        assert_eq!(
            web_link(Some("https://x.example/a".into())).as_deref(),
            Some("https://x.example/a")
        );
        assert!(validate_date("since", "2026-11-30T08:00:00Z").is_ok());
    }

    #[tokio::test]
    async fn open_refuses_a_missing_or_outdated_library() {
        let missing = Path::new("/nonexistent/feedlight.db");
        assert!(open(missing).await.unwrap_err().contains("wasn't found"));

        let mut db = library().await;
        // The test library has no _sqlx_migrations table, like a brand-new file.
        assert!(check_schema(&mut db).await.is_err());
        sqlx::raw_sql(
            "CREATE TABLE _sqlx_migrations (version INTEGER, success INTEGER);
             INSERT INTO _sqlx_migrations VALUES (5, 1);",
        )
        .execute(&mut db)
        .await
        .unwrap();
        assert!(check_schema(&mut db).await.is_err());
        sqlx::raw_sql("INSERT INTO _sqlx_migrations VALUES (6, 1);")
            .execute(&mut db)
            .await
            .unwrap();
        assert!(check_schema(&mut db).await.is_ok());
    }
}
