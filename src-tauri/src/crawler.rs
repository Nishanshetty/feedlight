use chrono::{DateTime, Duration as ChronoDuration, Local, NaiveDateTime, NaiveTime, Utc};
use feed_rs::parser;
use reqwest::{header, Client, StatusCode};
use scraper::{Html, Selector};
use serde::Serialize;
use sqlx::{sqlite::SqlitePool, Row};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use tokio::sync::{Mutex, Semaphore};
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::commands::feed::strip_html;

const DEFAULT_REFRESH_INTERVAL_SECS: u64 = 3600; // 1 hour
const TICK_SECS: u64 = 60; // how often the loop checks whether a refresh is due
const STARTUP_POLL_SECS: u64 = 5; // how often to check for the schema at launch
/// At launch, refresh unless the last refresh finished less than this long ago,
/// so quick restarts don't refetch everything.
const LAUNCH_MIN_GAP_SECS: i64 = 5 * 60;
/// After a refresh in which every feed failed (e.g. still offline after wake),
/// wait this long before trying again instead of waiting a whole interval.
const FAILED_RETRY_SECS: i64 = 5 * 60;
const MAX_CONCURRENT_FETCHES: usize = 6;
/// How long to wait for a feed's https:// address before falling back to
/// http://, so sites without HTTPS can't slow a refresh much.
const HTTPS_TRY_TIMEOUT_SECS: u64 = 10;
/// The crawler reads columns added by migration 8. Migrations are applied when
/// the frontend opens the database, so the crawler waits until this version.
const REQUIRED_SCHEMA_VERSION: i64 = 8;
const MAX_ITEMS_PER_FEED: usize = 50;
const MAX_ITEM_AGE_DAYS: i64 = 30;
const MAX_FEED_CATEGORY_TAGS: usize = 8;
/// How many items' languages are detected at the same time after a store.
const MAX_CONCURRENT_LANG_DETECTS: usize = 2;

#[derive(Serialize, Clone)]
pub struct RefreshResult {
    pub new_items: usize,
    pub feeds_checked: usize,
    pub feeds_failed: usize,
    /// (feed title, new article count) for feeds with new articles; used for
    /// the notification banner, not sent to the frontend.
    #[serde(skip)]
    pub new_by_feed: Vec<(String, usize)>,
}

/// Shared between the background loop and the manual refresh command: only one
/// refresh runs at a time, and both see when the last one completed.
#[derive(Default)]
pub struct RefreshState {
    lock: Mutex<()>,
    /// When the last refresh with at least one successful feed finished.
    last_success: std::sync::Mutex<Option<DateTime<Utc>>>,
    /// When the last refresh (successful or not) finished.
    last_attempt: std::sync::Mutex<Option<DateTime<Utc>>>,
    /// Whether a refresh is running right now (shown as "Syncing…").
    running: AtomicBool,
}

/// Marks a refresh as running until dropped, calling `notify` with the new
/// status both ways — so the status is cleared even if the refresh errors out
/// or panics partway.
struct RunningGuard<'a, F: Fn(bool)> {
    running: &'a AtomicBool,
    notify: F,
}

impl<F: Fn(bool)> Drop for RunningGuard<'_, F> {
    fn drop(&mut self) {
        self.running.store(false, Ordering::SeqCst);
        (self.notify)(false);
    }
}

impl RefreshState {
    fn last_success(&self) -> Option<DateTime<Utc>> {
        *self.last_success.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn last_attempt(&self) -> Option<DateTime<Utc>> {
        *self.last_attempt.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn record(&self, at: DateTime<Utc>, succeeded: bool) {
        *self.last_attempt.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
        if succeeded {
            *self.last_success.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
        }
    }

    fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    fn mark_running<F: Fn(bool)>(&self, notify: F) -> RunningGuard<'_, F> {
        self.running.store(true, Ordering::SeqCst);
        notify(true);
        RunningGuard {
            running: &self.running,
            notify,
        }
    }

    fn seed_last_success(&self, at: Option<DateTime<Utc>>) {
        let mut guard = self.last_success.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            *guard = at;
        }
    }
}

async fn get_pool(app: &AppHandle) -> Result<SqlitePool, String> {
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("App data dir error: {e}"))?;
    let path = dir.join("feedlight.db");
    SqlitePool::connect(&format!("sqlite:{}", path.display()))
        .await
        .map_err(|e| format!("DB connect error: {e}"))
}

/// Whether the frontend has applied the migrations the crawler depends on.
async fn schema_ready(pool: &SqlitePool) -> bool {
    sqlx::query("SELECT MAX(version) AS v FROM _sqlx_migrations WHERE success = 1")
        .fetch_one(pool)
        .await
        .ok()
        .and_then(|r| r.try_get::<Option<i64>, _>("v").ok().flatten())
        .is_some_and(|v| v >= REQUIRED_SCHEMA_VERSION)
}

fn discover_feed_url(html: &str, base_url: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let sel = Selector::parse(
        "link[rel='alternate'][type='application/rss+xml'], \
         link[rel='alternate'][type='application/atom+xml']",
    )
    .ok()?;
    let href = doc.select(&sel).next()?.value().attr("href")?;
    if href.starts_with("http://") || href.starts_with("https://") {
        Some(href.to_string())
    } else {
        url::Url::parse(base_url)
            .ok()?
            .join(href)
            .ok()
            .map(|u| u.to_string())
    }
}

struct FeedItem {
    id: String,
    guid: String,
    title: Option<String>,
    link: Option<String>,
    content: Option<String>,
    published: Option<DateTime<Utc>>,
    author: Option<String>,
    thumbnail_url: Option<String>,
    categories: Vec<String>,
    /// The item's own language tag (Atom `xml:lang`), when it carries one.
    language: Option<String>,
}

/// Cache validators sent back to the server on the next fetch.
#[derive(Default, Clone)]
struct Validators {
    etag: Option<String>,
    last_modified: Option<String>,
}

enum FetchOutcome {
    /// The server answered 304: nothing changed since the last fetch.
    NotModified,
    Fetched {
        items: Vec<FeedItem>,
        validators: Validators,
        /// The feed's own language tag, the fallback when detection says nothing.
        feed_language: Option<String>,
    },
}

fn header_value(resp: &reqwest::Response, name: header::HeaderName) -> Option<String> {
    resp.headers()
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string)
}

async fn fetch_items(
    client: &Client,
    url: &str,
    validators: &Validators,
) -> Result<FetchOutcome, String> {
    let mut req = client.get(url);
    if let Some(etag) = &validators.etag {
        req = req.header(header::IF_NONE_MATCH, etag);
    }
    if let Some(lm) = &validators.last_modified {
        req = req.header(header::IF_MODIFIED_SINCE, lm);
    }
    let resp = req.send().await.map_err(|e| format!("Fetch error: {e}"))?;

    if resp.status() == StatusCode::NOT_MODIFIED {
        return Ok(FetchOutcome::NotModified);
    }
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }

    let content_type = header_value(&resp, header::CONTENT_TYPE).unwrap_or_default();
    let mut new_validators = Validators {
        etag: header_value(&resp, header::ETAG),
        last_modified: header_value(&resp, header::LAST_MODIFIED),
    };

    let body = resp.bytes().await.map_err(|e| e.to_string())?;

    // Auto-discover if we got HTML back
    let feed_bytes: Vec<u8> = if content_type.contains("text/html") {
        if parser::parse(body.as_ref()).is_ok() {
            body.to_vec()
        } else {
            let html = String::from_utf8_lossy(&body);
            let discovered = discover_feed_url(&html, url)
                .ok_or_else(|| "No feed found at this URL".to_string())?;
            let r = client
                .get(&discovered)
                .send()
                .await
                .map_err(|e| format!("Fetch error: {e}"))?;
            if !r.status().is_success() {
                return Err(format!("HTTP {} from {discovered}", r.status()));
            }
            // The validators above belong to the HTML page, not the feed.
            new_validators = Validators::default();
            r.bytes().await.map_err(|e| e.to_string())?.to_vec()
        }
    } else {
        body.to_vec()
    };

    let feed = parser::parse(feed_bytes.as_slice()).map_err(|e| e.to_string())?;

    let items = feed
        .entries
        .into_iter()
        .map(|entry| {
            let link = entry.links.first().map(|l| l.href.clone());
            let guid = if entry.id.is_empty() {
                link.clone().unwrap_or_else(|| Uuid::new_v4().to_string())
            } else {
                entry.id.clone()
            };
            let content = entry.summary.as_ref().map(|s| {
                let stripped = strip_html(&s.content);
                stripped.chars().take(300).collect::<String>()
            });
            let published = entry.published.or(entry.updated);
            let author = entry.authors.first().map(|a| a.name.clone());
            let thumbnail_url = entry
                .media
                .iter()
                .flat_map(|m| m.thumbnails.iter())
                .next()
                .map(|t| t.image.uri.clone());
            let categories = entry
                .categories
                .iter()
                .map(|c| c.term.trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            FeedItem {
                id: Uuid::new_v4().to_string(),
                guid,
                title: entry.title.map(|t| t.content),
                link,
                content,
                published,
                author,
                thumbnail_url,
                categories,
                language: entry
                    .language
                    .as_deref()
                    .and_then(crate::languages::normalize_declared_tag),
            }
        })
        .collect();

    Ok(FetchOutcome::Fetched {
        items,
        validators: new_validators,
        feed_language: feed
            .language
            .as_deref()
            .and_then(crate::languages::normalize_declared_tag),
    })
}

/// The items worth storing: the newest `MAX_ITEMS_PER_FEED`, none older than
/// `MAX_ITEM_AGE_DAYS`. This is the same rule `prune_feed` applies afterwards,
/// so items it would delete are never inserted (and then re-inserted as "new"
/// on every refresh). Undated items are kept but sort last, as in SQLite.
fn items_to_keep(mut items: Vec<FeedItem>, now: DateTime<Utc>) -> Vec<FeedItem> {
    let cutoff = now - ChronoDuration::days(MAX_ITEM_AGE_DAYS);
    items.retain(|i| i.published.is_none_or(|p| p >= cutoff));
    // Stable sort: newest first, undated last, feed order otherwise.
    items.sort_by_key(|i| std::cmp::Reverse(i.published));
    items.truncate(MAX_ITEMS_PER_FEED);
    items
}

/// Find-or-create a tag by its normalized name, returning its id. Used to turn
/// RSS `<category>` terms into tags during crawl.
async fn upsert_tag(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    name: &str,
) -> Result<Option<String>, sqlx::Error> {
    let norm = name.trim().to_lowercase();
    if norm.is_empty() {
        return Ok(None);
    }
    let id = Uuid::new_v4().to_string();
    sqlx::query(
        "INSERT INTO tags (id, name, name_norm) VALUES (?, ?, ?) ON CONFLICT(name_norm) DO NOTHING",
    )
    .bind(&id)
    .bind(name.trim())
    .bind(&norm)
    .execute(&mut **tx)
    .await?;

    let row = sqlx::query("SELECT id FROM tags WHERE name_norm = ?")
        .bind(&norm)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(row.map(|r| r.get::<String, _>("id")))
}

const NOW_SQL: &str = "strftime('%Y-%m-%dT%H:%M:%SZ','now')";

/// Writes one feed's items in a single transaction and returns the guids of the
/// items that were new. Any error rolls the whole feed back, so a refresh is
/// never half-applied; the feed is simply retried next time. The language is
/// written from the item's own tag; an existing item's language is only filled
/// while still `NULL`, never overwritten (a detected language outranks anything
/// a later fetch carries).
async fn store_items(
    pool: &SqlitePool,
    feed_id: &str,
    items: &[FeedItem],
    validators: &Validators,
) -> Result<Vec<String>, sqlx::Error> {
    let default_tag_ids: Vec<String> =
        sqlx::query("SELECT tag_id FROM feed_default_tags WHERE feed_id = ?")
            .bind(feed_id)
            .fetch_all(pool)
            .await?
            .iter()
            .map(|r| r.get::<String, _>("tag_id"))
            .collect();

    let mut tx = pool.begin().await?;
    let mut new_guids: Vec<String> = Vec::new();

    for item in items {
        let existing: Option<String> =
            sqlx::query("SELECT id FROM feed_items WHERE feed_id = ? AND guid = ?")
                .bind(feed_id)
                .bind(&item.guid)
                .fetch_optional(&mut *tx)
                .await?
                .map(|r| r.get::<String, _>("id"));

        if existing.is_some() {
            // Existing item — refresh mutable fields, leave tags alone. The
            // language is only filled while still NULL: detection (and the
            // feed-tag fallback) must never be overwritten by a refetch.
            sqlx::query(
                "UPDATE feed_items SET title = ?, content = ?, author = ?, thumbnail_url = ?,
                       language = COALESCE(language, ?)
                 WHERE feed_id = ? AND guid = ?",
            )
            .bind(&item.title)
            .bind(&item.content)
            .bind(&item.author)
            .bind(&item.thumbnail_url)
            .bind(&item.language)
            .bind(feed_id)
            .bind(&item.guid)
            .execute(&mut *tx)
            .await?;
            continue;
        }

        // New item — insert, then apply feed-category + per-feed default tags.
        sqlx::query(
            "INSERT INTO feed_items
               (id, feed_id, title, link, content, published_at, guid, author, thumbnail_url, language)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&item.id)
        .bind(feed_id)
        .bind(&item.title)
        .bind(&item.link)
        .bind(&item.content)
        .bind(item.published.map(|p| p.to_rfc3339()))
        .bind(&item.guid)
        .bind(&item.author)
        .bind(&item.thumbnail_url)
        .bind(&item.language)
        .execute(&mut *tx)
        .await?;
        new_guids.push(item.guid.clone());

        for term in item.categories.iter().take(MAX_FEED_CATEGORY_TAGS) {
            if let Some(tag_id) = upsert_tag(&mut tx, term).await? {
                sqlx::query(
                    "INSERT OR IGNORE INTO item_tags (item_id, tag_id, source) VALUES (?, ?, 'feed')",
                )
                .bind(&item.id)
                .bind(&tag_id)
                .execute(&mut *tx)
                .await?;
            }
        }
        for tag_id in &default_tag_ids {
            sqlx::query(
                "INSERT OR IGNORE INTO item_tags (item_id, tag_id, source) VALUES (?, ?, 'feed_default')",
            )
            .bind(&item.id)
            .bind(tag_id)
            .execute(&mut *tx)
            .await?;
        }
    }

    sqlx::query(&format!(
        "UPDATE feeds SET last_fetched_at = {NOW_SQL}, etag = ?, last_modified = ?,
           last_error = NULL, error_count = 0
         WHERE id = ?"
    ))
    .bind(&validators.etag)
    .bind(&validators.last_modified)
    .bind(feed_id)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(new_guids)
}

/// Fills in `feed_items.language` for the just-stored items that carry none:
/// whatlang on title + stored summary, accepted only when it is reliable
/// (confidence > 0.9) and mapped to an IANA base code; the feed's own tag is
/// the fallback, then the value stays NULL. Runs in the background after
/// `store_items`, so it never delays the refresh event. Scoped to the guids
/// this refresh inserted (older items stay untouched until their next refresh)
/// and written in one transaction (no autocommit per row). Existing values are
/// never touched (`WHERE language IS NULL`).
async fn detect_item_languages(
    pool: &SqlitePool,
    feed_id: &str,
    guids: &[String],
    feed_language: Option<&str>,
) {
    // Detection is CPU-bound per item, so compute all languages first and hold
    // the write lock only for the single update transaction at the end.
    let mut decided: Vec<(String, &str)> = Vec::new();
    for chunk in guids.chunks(400) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT id, title, content FROM feed_items \
             WHERE feed_id = ? AND language IS NULL AND guid IN ({placeholders})"
        );
        let mut query = sqlx::query(&sql).bind(feed_id);
        for guid in chunk {
            query = query.bind(guid);
        }
        let rows = match query.fetch_all(pool).await {
            Ok(rows) => rows,
            Err(e) => {
                eprintln!("Language detection query failed for {feed_id}: {e}");
                return;
            }
        };
        for row in rows {
            let id: String = row.get("id");
            let title: Option<String> = row.get("title");
            let content: Option<String> = row.get("content");
            let text = [title, content]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" ");
            let language = whatlang::detect(&text)
                .filter(|info| info.is_reliable())
                .and_then(|info| crate::languages::iana_base(info.lang().code()));
            if let Some(language) = language.or(feed_language) {
                decided.push((id, language));
            }
        }
    }

    if decided.is_empty() {
        return;
    }
    let mut tx = match pool.begin().await {
        Ok(tx) => tx,
        Err(e) => {
            eprintln!("Language detection transaction failed for {feed_id}: {e}");
            return;
        }
    };
    for (id, language) in &decided {
        if let Err(e) =
            sqlx::query("UPDATE feed_items SET language = ? WHERE id = ? AND language IS NULL")
                .bind(language)
                .bind(id)
                .execute(&mut *tx)
                .await
        {
            eprintln!("Language write failed for item {id}: {e}");
        }
    }
    if let Err(e) = tx.commit().await {
        eprintln!("Language detection commit failed for {feed_id}: {e}");
    }
}

/// A 304: the feed was checked and is unchanged.
async fn mark_not_modified(pool: &SqlitePool, feed_id: &str) -> Result<(), sqlx::Error> {
    sqlx::query(&format!(
        "UPDATE feeds SET last_fetched_at = {NOW_SQL}, last_error = NULL, error_count = 0
         WHERE id = ?"
    ))
    .bind(feed_id)
    .execute(pool)
    .await
    .map(|_| ())
}

async fn mark_failed(pool: &SqlitePool, feed_id: &str, error: &str) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE feeds SET last_error = ?, error_count = error_count + 1 WHERE id = ?")
        .bind(error)
        .bind(feed_id)
        .execute(pool)
        .await
        .map(|_| ())
}

/// Deletes items older than `MAX_ITEM_AGE_DAYS` or beyond the newest
/// `MAX_ITEMS_PER_FEED`, keeping starred and highlighted ones. The cutoff is
/// computed here in the same RFC 3339 form as stored `published_at` values so
/// the text comparison is correct.
async fn prune_feed(
    pool: &SqlitePool,
    feed_id: &str,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let cutoff = (now - ChronoDuration::days(MAX_ITEM_AGE_DAYS)).to_rfc3339();
    sqlx::query(
        "DELETE FROM feed_items
         WHERE feed_id = ?
           AND id NOT IN (SELECT item_id FROM item_states WHERE is_starred = 1)
           AND id NOT IN (SELECT item_id FROM highlights)
           AND (
             published_at < ?
             OR id NOT IN (
               SELECT id FROM feed_items
               WHERE feed_id = ?
               ORDER BY published_at DESC
               LIMIT ?
             )
           )",
    )
    .bind(feed_id)
    .bind(&cutoff)
    .bind(feed_id)
    .bind(MAX_ITEMS_PER_FEED as i64)
    .execute(pool)
    .await
    .map(|_| ())
}

struct FeedToFetch {
    id: String,
    url: String,
    title: Option<String>,
    validators: Validators,
}

// ─── Upgrading http:// feeds to HTTPS ────────────────────────────────────────
//
// Feeds added with an http:// address travel unencrypted, so anyone on the same
// network could change them. On refresh, an http:// feed is first tried over
// https:// (once per launch); if that returns a valid feed, the feed's address
// is switched in place, keeping its id and everything attached to it.

/// Feeds whose https:// address was already tried since launch.
static HTTPS_TRIED: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// The https:// form of an http:// address on the default port, or `None`.
fn https_variant(url: &str) -> Option<String> {
    let mut parsed = url::Url::parse(url).ok()?;
    if parsed.scheme() != "http" || parsed.port().is_some() {
        return None;
    }
    parsed.set_scheme("https").ok()?;
    Some(parsed.to_string())
}

/// True the first time it's called for a feed since launch.
fn first_https_attempt(feed_id: &str) -> bool {
    HTTPS_TRIED
        .lock()
        .map(|mut tried| tried.insert(feed_id.to_string()))
        .unwrap_or(false)
}

/// Switches a feed to its https:// address. Returns false, changing nothing,
/// when another feed already has that address (the user follows both).
async fn upgrade_feed_url(
    pool: &SqlitePool,
    feed_id: &str,
    https_url: &str,
) -> Result<bool, sqlx::Error> {
    let done = sqlx::query(
        "UPDATE feeds SET url = ? WHERE id = ? AND NOT EXISTS (SELECT 1 FROM feeds WHERE url = ?)",
    )
    .bind(https_url)
    .bind(feed_id)
    .bind(https_url)
    .execute(pool)
    .await?;
    Ok(done.rows_affected() == 1)
}

async fn do_refresh(pool: &SqlitePool) -> Result<RefreshResult, String> {
    let client = Client::builder()
        .user_agent("Mozilla/5.0 (compatible; Feedlight/0.1)")
        .timeout(Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;
    // For trying http:// feeds over https://. It refuses redirects back to
    // http://, so a site that bounces HTTPS to plain HTTP doesn't count.
    let https_client = Client::builder()
        .user_agent("Mozilla/5.0 (compatible; Feedlight/0.1)")
        .timeout(Duration::from_secs(HTTPS_TRY_TIMEOUT_SECS))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            if attempt.url().scheme() == "https" && attempt.previous().len() < 10 {
                attempt.follow()
            } else {
                attempt.stop()
            }
        }))
        .build()
        .map_err(|e| e.to_string())?;

    let feeds: Vec<FeedToFetch> = sqlx::query(
        "SELECT f.id, f.url, f.title, f.etag, f.last_modified
         FROM feeds f JOIN subscriptions s ON s.feed_id = f.id",
    )
    .fetch_all(pool)
    .await
    .map_err(|e| format!("Failed to query feeds: {e}"))?
    .iter()
    .map(|row| FeedToFetch {
        id: row.get("id"),
        url: row.get("url"),
        title: row.get("title"),
        validators: Validators {
            etag: row.get("etag"),
            last_modified: row.get("last_modified"),
        },
    })
    .collect();

    let feeds_checked = feeds.len();
    let mut new_items = 0usize;
    let mut feeds_failed = 0usize;
    let mut new_by_feed: Vec<(String, usize)> = Vec::new();

    // Fetch several feeds at once; write to the database one feed at a time as
    // each fetch completes.
    let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_FETCHES));
    // Language detection runs after each feed is stored, in the background and
    // a couple of items at a time, so it never delays the refresh event.
    let lang_permits = Arc::new(Semaphore::new(MAX_CONCURRENT_LANG_DETECTS));
    let mut fetches = JoinSet::new();
    for feed in feeds {
        let client = client.clone();
        let https_client = https_client.clone();
        let permits = permits.clone();
        fetches.spawn(async move {
            let _permit = permits.acquire_owned().await;
            // Try https:// first; keep it only if it returns a valid feed.
            if let Some(https_url) =
                https_variant(&feed.url).filter(|_| first_https_attempt(&feed.id))
            {
                if let Ok(outcome) = fetch_items(&https_client, &https_url, &feed.validators).await
                {
                    return (feed, Ok(outcome), Some(https_url));
                }
            }
            let outcome = fetch_items(&client, &feed.url, &feed.validators).await;
            (feed, outcome, None)
        });
    }

    while let Some(joined) = fetches.join_next().await {
        let Ok((feed, outcome, https_url)) = joined else {
            feeds_failed += 1;
            continue;
        };
        let now = Utc::now();
        let result: Result<usize, String> = match outcome {
            Ok(FetchOutcome::NotModified) => mark_not_modified(pool, &feed.id)
                .await
                .map(|_| 0)
                .map_err(|e| e.to_string()),
            Ok(FetchOutcome::Fetched {
                items,
                validators,
                feed_language,
            }) => {
                let items = items_to_keep(items, now);
                let stored = store_items(pool, &feed.id, &items, &validators).await;
                match stored {
                    Ok(new_guids) => {
                        let pool = pool.clone();
                        let feed_id = feed.id.clone();
                        let permits = lang_permits.clone();
                        let detection_guids = new_guids.clone();
                        tokio::spawn(async move {
                            let _permit = permits.acquire_owned().await;
                            detect_item_languages(
                                &pool,
                                &feed_id,
                                &detection_guids,
                                feed_language.as_deref(),
                            )
                            .await;
                        });
                        Ok(new_guids.len())
                    }
                    Err(e) => Err(e.to_string()),
                }
            }
            Err(e) => Err(e),
        };

        match result {
            Ok(feed_new) => {
                new_items += feed_new;
                if feed_new > 0 {
                    let title = feed.title.clone().unwrap_or_else(|| feed.url.clone());
                    new_by_feed.push((title, feed_new));
                }
                // Best-effort; outside the refresh transaction.
                if let Err(e) = prune_feed(pool, &feed.id, now).await {
                    eprintln!("Prune failed for {}: {e}", feed.url);
                }
                if let Some(https_url) = https_url {
                    match upgrade_feed_url(pool, &feed.id, &https_url).await {
                        Ok(true) => eprintln!("Upgraded {} to {https_url}", feed.url),
                        Ok(false) => {
                            eprintln!("Kept {}: another feed already uses {https_url}", feed.url)
                        }
                        Err(e) => eprintln!("Couldn't upgrade {}: {e}", feed.url),
                    }
                }
            }
            Err(e) => {
                feeds_failed += 1;
                eprintln!("Refresh failed for {}: {e}", feed.url);
                let _ = mark_failed(pool, &feed.id, &e).await;
            }
        }
    }

    Ok(RefreshResult {
        new_items,
        feeds_checked,
        feeds_failed,
        new_by_feed,
    })
}

#[derive(Serialize, Clone)]
struct RefreshStatus {
    running: bool,
}

/// Runs one refresh while holding the refresh lock, records when it finished
/// and tells the frontend: `feedlight://refresh-status` when it starts and ends,
/// `feedlight://feeds-refreshed` with the result. A refresh that starts while
/// another is running waits for it to finish first.
async fn refresh_locked(app: &AppHandle, pool: &SqlitePool) -> Result<RefreshResult, String> {
    let state = app.state::<RefreshState>();
    let _lock = state.lock.lock().await;
    let _running = state.mark_running(|running| {
        let _ = app.emit("feedlight://refresh-status", RefreshStatus { running });
    });
    let result = do_refresh(pool).await?;
    let succeeded = result.feeds_checked == 0 || result.feeds_failed < result.feeds_checked;
    state.record(Utc::now(), succeeded);
    let _ = app.emit("feedlight://feeds-refreshed", result.clone());
    Ok(result)
}

/// When to refresh automatically, from the user's settings.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Schedule {
    Manual,
    Every(i64),
    DailyAt(NaiveTime),
}

fn parse_daily_at(value: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(value.trim(), "%H:%M").ok()
}

/// Reads the schedule from the settings store: `refresh_interval_secs` (`0`
/// means manual only) and, when set, `refresh_daily_at` ("HH:MM", local time)
/// for once a day.
fn read_schedule(app: &AppHandle) -> Schedule {
    let store = app.store("settings.json").ok();
    let interval = store
        .as_ref()
        .and_then(|s| s.get("refresh_interval_secs"))
        .and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f as u64)))
        .unwrap_or(DEFAULT_REFRESH_INTERVAL_SECS);
    if interval == 0 {
        return Schedule::Manual;
    }
    let daily_at = store
        .as_ref()
        .and_then(|s| s.get("refresh_daily_at"))
        .and_then(|v| v.as_str().and_then(parse_daily_at));
    match daily_at {
        Some(t) => Schedule::DailyAt(t),
        None => Schedule::Every(interval as i64),
    }
}

/// Whether a refresh is due. Times are local wall-clock times, so a Mac that
/// slept through a scheduled time refreshes on the first check after waking.
/// `at_launch` also refreshes when the app has just started, unless the last
/// refresh was very recent.
fn is_refresh_due(
    schedule: Schedule,
    now: NaiveDateTime,
    last: Option<NaiveDateTime>,
    at_launch: bool,
) -> bool {
    if schedule == Schedule::Manual {
        return false;
    }
    let Some(last) = last else {
        return true;
    };
    if at_launch && (now - last).num_seconds() >= LAUNCH_MIN_GAP_SECS {
        return true;
    }
    match schedule {
        Schedule::Manual => false,
        Schedule::Every(secs) => (now - last).num_seconds() >= secs,
        Schedule::DailyAt(time) => {
            // The most recent scheduled time at or before now.
            let today = now.date().and_time(time);
            let slot = if now >= today {
                today
            } else {
                today - ChronoDuration::days(1)
            };
            last < slot
        }
    }
}

/// After a refresh where every feed failed, wait a little before retrying.
fn retry_blocked(
    now: DateTime<Utc>,
    last_success: Option<DateTime<Utc>>,
    last_attempt: Option<DateTime<Utc>>,
) -> bool {
    match last_attempt {
        Some(attempt) if last_success.is_none_or(|s| attempt > s) => {
            (now - attempt).num_seconds() < FAILED_RETRY_SECS
        }
        _ => false,
    }
}

/// When the last refresh finished, per the database: the newest
/// `last_fetched_at` across subscribed feeds.
async fn last_fetched_from_db(pool: &SqlitePool) -> Option<DateTime<Utc>> {
    let row = sqlx::query(
        "SELECT MAX(f.last_fetched_at) AS t FROM feeds f JOIN subscriptions s ON s.feed_id = f.id",
    )
    .fetch_one(pool)
    .await
    .ok()?;
    let t: Option<String> = row.try_get("t").ok()?;
    DateTime::parse_from_rfc3339(&t?)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn to_local(t: DateTime<Utc>) -> NaiveDateTime {
    t.with_timezone(&Local).naive_local()
}

/// Background loop — spawned once on app startup. Waits for the database
/// schema, refreshes at launch, then checks every `TICK_SECS` whether the
/// schedule says a refresh is due. Settings changes take effect within a
/// minute without a restart.
pub async fn run_crawler(app: AppHandle) {
    let pool = loop {
        if let Ok(pool) = get_pool(&app).await {
            if schema_ready(&pool).await {
                break pool;
            }
            pool.close().await;
        }
        tokio::time::sleep(Duration::from_secs(STARTUP_POLL_SECS)).await;
    };

    let state = app.state::<RefreshState>();
    state.seed_last_success(last_fetched_from_db(&pool).await);

    let mut at_launch = true;
    loop {
        let now = Utc::now();
        let due = is_refresh_due(
            read_schedule(&app),
            to_local(now),
            state.last_success().map(to_local),
            at_launch,
        ) && !retry_blocked(now, state.last_success(), state.last_attempt());

        if due {
            match refresh_locked(&app, &pool).await {
                Ok(result) => crate::notify::notify_new_articles(&app, &result.new_by_feed),
                Err(e) => {
                    eprintln!("Background crawler error: {e}");
                    state.record(Utc::now(), false);
                }
            }
        }
        at_launch = false;

        tokio::time::sleep(Duration::from_secs(TICK_SECS)).await;
    }
}

/// Tauri command — whether a refresh is running. The frontend asks once on load,
/// because the launch refresh can start before it listens for
/// `feedlight://refresh-status`.
#[tauri::command]
pub fn is_refreshing(state: tauri::State<'_, RefreshState>) -> bool {
    state.is_running()
}

/// Tauri command — called by the refresh button for an immediate refresh.
#[tauri::command]
pub async fn refresh_feeds_now(app: AppHandle) -> Result<RefreshResult, String> {
    let pool = get_pool(&app).await?;
    if !schema_ready(&pool).await {
        pool.close().await;
        return Err("The database is still starting up — try again in a moment".into());
    }
    let result = refresh_locked(&app, &pool).await;
    pool.close().await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{NaiveDate, TimeZone};
    use sqlx::sqlite::SqlitePoolOptions;

    fn item(guid: &str, published: Option<DateTime<Utc>>) -> FeedItem {
        FeedItem {
            id: Uuid::new_v4().to_string(),
            guid: guid.to_string(),
            title: Some(guid.to_string()),
            link: None,
            content: None,
            published,
            author: None,
            thumbnail_url: None,
            categories: vec![],
            language: None,
        }
    }

    fn at(y: i32, m: u32, d: u32, h: u32, min: u32) -> NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }

    fn seven_am() -> Schedule {
        Schedule::DailyAt(NaiveTime::from_hms_opt(7, 0, 0).unwrap())
    }

    // ─── items_to_keep ───────────────────────────────────────────────────────

    #[test]
    fn drops_items_older_than_the_age_limit() {
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        let kept = items_to_keep(
            vec![
                item("new", Some(now - ChronoDuration::days(1))),
                item(
                    "old",
                    Some(now - ChronoDuration::days(MAX_ITEM_AGE_DAYS + 1)),
                ),
                item("undated", None),
            ],
            now,
        );
        let guids: Vec<&str> = kept.iter().map(|i| i.guid.as_str()).collect();
        assert_eq!(guids, ["new", "undated"]);
    }

    #[test]
    fn keeps_only_the_newest_items() {
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        let items: Vec<FeedItem> = (0..MAX_ITEMS_PER_FEED + 10)
            .map(|i| item(&i.to_string(), Some(now - ChronoDuration::hours(i as i64))))
            .rev() // oldest first, as some feeds list them
            .collect();
        let kept = items_to_keep(items, now);
        assert_eq!(kept.len(), MAX_ITEMS_PER_FEED);
        assert_eq!(kept[0].guid, "0");
        assert_eq!(
            kept.last().unwrap().guid,
            (MAX_ITEMS_PER_FEED - 1).to_string()
        );
    }

    // ─── is_refresh_due ──────────────────────────────────────────────────────

    #[test]
    fn manual_never_refreshes_automatically() {
        let now = at(2026, 12, 1, 9, 0);
        assert!(!is_refresh_due(Schedule::Manual, now, None, true));
    }

    #[test]
    fn first_refresh_is_due_when_never_refreshed() {
        let now = at(2026, 12, 1, 9, 0);
        assert!(is_refresh_due(Schedule::Every(3600), now, None, false));
        assert!(is_refresh_due(seven_am(), now, None, false));
    }

    #[test]
    fn interval_is_due_once_elapsed() {
        let now = at(2026, 12, 1, 9, 0);
        let every_hour = Schedule::Every(3600);
        assert!(!is_refresh_due(
            every_hour,
            now,
            Some(at(2026, 12, 1, 8, 30)),
            false
        ));
        assert!(is_refresh_due(
            every_hour,
            now,
            Some(at(2026, 12, 1, 8, 0)),
            false
        ));
        // After a night's sleep the wall clock is far past the interval.
        assert!(is_refresh_due(
            every_hour,
            now,
            Some(at(2026, 11, 30, 23, 0)),
            false
        ));
    }

    #[test]
    fn launch_refreshes_unless_very_recent() {
        let now = at(2026, 12, 1, 9, 0);
        let daily = seven_am();
        assert!(is_refresh_due(
            daily,
            now,
            Some(at(2026, 12, 1, 8, 0)),
            true
        ));
        assert!(!is_refresh_due(
            daily,
            now,
            Some(at(2026, 12, 1, 8, 58)),
            true
        ));
        // The same last refresh isn't due without the launch rule.
        assert!(!is_refresh_due(
            daily,
            now,
            Some(at(2026, 12, 1, 8, 0)),
            false
        ));
    }

    #[test]
    fn daily_is_due_after_the_scheduled_time() {
        let daily = seven_am();
        let last = Some(at(2026, 11, 30, 22, 0));
        assert!(!is_refresh_due(daily, at(2026, 12, 1, 6, 59), last, false));
        assert!(is_refresh_due(daily, at(2026, 12, 1, 7, 0), last, false));
        // Already refreshed after today's slot.
        let after = Some(at(2026, 12, 1, 7, 1));
        assert!(!is_refresh_due(daily, at(2026, 12, 1, 18, 0), after, false));
    }

    #[test]
    fn daily_catches_up_after_sleeping_through_the_slot() {
        // Mac asleep from 23:00 until 10:00: the 07:00 refresh runs on wake.
        let last = Some(at(2026, 11, 30, 23, 0));
        assert!(is_refresh_due(
            seven_am(),
            at(2026, 12, 1, 10, 0),
            last,
            false
        ));
    }

    #[test]
    fn parses_daily_time() {
        assert_eq!(parse_daily_at("07:30"), NaiveTime::from_hms_opt(7, 30, 0));
        assert_eq!(parse_daily_at("25:00"), None);
        assert_eq!(parse_daily_at(""), None);
    }

    // ─── running status ──────────────────────────────────────────────────────

    #[test]
    fn running_status_is_set_then_cleared_with_notifications() {
        let state = RefreshState::default();
        let seen = std::cell::RefCell::new(Vec::new());
        {
            let _guard = state.mark_running(|r| seen.borrow_mut().push(r));
            assert!(state.is_running());
        }
        assert!(!state.is_running());
        assert_eq!(*seen.borrow(), [true, false]);
    }

    #[test]
    fn running_status_is_cleared_when_a_refresh_fails() {
        fn failing_refresh(state: &RefreshState) -> Result<(), String> {
            let _guard = state.mark_running(|_| {});
            Err("DB connect error".into())
        }
        let state = RefreshState::default();
        assert!(failing_refresh(&state).is_err());
        assert!(!state.is_running());
    }

    // ─── retry_blocked ───────────────────────────────────────────────────────

    #[test]
    fn waits_before_retrying_a_refresh_where_every_feed_failed() {
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 9, 0, 0).unwrap();
        let ok = Some(now - ChronoDuration::hours(2));
        let failed_recently = Some(now - ChronoDuration::minutes(1));
        let failed_long_ago = Some(now - ChronoDuration::minutes(10));
        assert!(retry_blocked(now, ok, failed_recently));
        assert!(!retry_blocked(now, ok, failed_long_ago));
        // The last attempt succeeded: nothing to back off from.
        assert!(!retry_blocked(now, failed_recently, failed_recently));
        assert!(!retry_blocked(now, None, None));
    }

    // ─── store_items + prune_feed ────────────────────────────────────────────

    async fn test_db() -> SqlitePool {
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        for m in crate::migrations::all() {
            sqlx::raw_sql(m.sql).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO feeds (id, url) VALUES ('f1', 'https://example.com/feed')")
            .execute(&pool)
            .await
            .unwrap();
        pool
    }

    #[test]
    fn https_variant_only_upgrades_plain_http_on_the_default_port() {
        assert_eq!(
            https_variant("http://paulgraham.com/rss.html").as_deref(),
            Some("https://paulgraham.com/rss.html")
        );
        assert_eq!(
            https_variant("http://example.com/feed?format=rss").as_deref(),
            Some("https://example.com/feed?format=rss")
        );
        assert_eq!(
            https_variant("http://example.com:80/feed").as_deref(),
            Some("https://example.com/feed"),
            "port 80 is the default, so it's dropped"
        );
        assert_eq!(https_variant("http://example.com:8080/feed"), None);
        assert_eq!(https_variant("https://example.com/feed"), None);
        assert_eq!(https_variant("feedlight://saved"), None);
        assert_eq!(https_variant("not a url"), None);
    }

    #[test]
    fn https_is_tried_once_per_feed_per_launch() {
        assert!(first_https_attempt("once-test-a"));
        assert!(!first_https_attempt("once-test-a"));
        assert!(first_https_attempt("once-test-b"));
    }

    #[tokio::test]
    async fn upgrading_keeps_the_feed_and_its_articles() {
        let pool = test_db().await;
        sqlx::raw_sql(
            "INSERT INTO feeds (id, url) VALUES ('old', 'http://old.example/feed');
             INSERT INTO feed_items (id, feed_id, guid) VALUES ('i1', 'old', 'g1');",
        )
        .execute(&pool)
        .await
        .unwrap();

        assert!(upgrade_feed_url(&pool, "old", "https://old.example/feed")
            .await
            .unwrap());
        let row = sqlx::query("SELECT url FROM feeds WHERE id = 'old'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row.get::<String, _>("url"), "https://old.example/feed");
        assert_eq!(item_count(&pool).await, 1, "articles stay with the feed");
    }

    #[tokio::test]
    async fn upgrading_skips_an_address_another_feed_already_has() {
        let pool = test_db().await;
        // f1 (from test_db) already is https://example.com/feed.
        sqlx::query("INSERT INTO feeds (id, url) VALUES ('dup', 'http://example.com/feed')")
            .execute(&pool)
            .await
            .unwrap();

        assert!(!upgrade_feed_url(&pool, "dup", "https://example.com/feed")
            .await
            .unwrap());
        let row = sqlx::query("SELECT url FROM feeds WHERE id = 'dup'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row.get::<String, _>("url"), "http://example.com/feed");
    }

    async fn item_count(pool: &SqlitePool) -> i64 {
        sqlx::query("SELECT COUNT(*) AS n FROM feed_items")
            .fetch_one(pool)
            .await
            .unwrap()
            .get("n")
    }

    /// Simulates one refresh of feed `f1` with the given entries.
    async fn refresh_with(pool: &SqlitePool, entries: Vec<FeedItem>, now: DateTime<Utc>) -> usize {
        let items = items_to_keep(entries, now);
        let new = store_items(pool, "f1", &items, &Validators::default())
            .await
            .unwrap();
        prune_feed(pool, "f1", now).await.unwrap();
        new.len()
    }

    #[tokio::test]
    async fn old_entries_are_not_reinserted_as_new_on_every_refresh() {
        let pool = test_db().await;
        let now = Utc::now();
        // A podcast-style feed that keeps entries far older than the age limit,
        // and more entries than the per-feed limit.
        let entries = || -> Vec<FeedItem> {
            (0..MAX_ITEMS_PER_FEED as i64 + 20)
                .map(|i| item(&format!("ep{i}"), Some(now - ChronoDuration::days(i))))
                .collect()
        };

        let first = refresh_with(&pool, entries(), now).await;
        assert_eq!(first as i64, MAX_ITEM_AGE_DAYS + 1); // days 0..=30
        assert_eq!(item_count(&pool).await, MAX_ITEM_AGE_DAYS + 1);

        let second = refresh_with(&pool, entries(), now).await;
        assert_eq!(second, 0, "nothing new on an unchanged feed");
        assert_eq!(item_count(&pool).await, MAX_ITEM_AGE_DAYS + 1);
    }

    #[tokio::test]
    async fn prune_uses_the_stored_date_format() {
        let pool = test_db().await;
        let now = Utc.with_ymd_and_hms(2026, 12, 1, 12, 0, 0).unwrap();
        // Same calendar day as the cutoff, but after it: must be kept. A
        // comparison against SQLite's "YYYY-MM-DD HH:MM:SS" text got this wrong.
        let just_inside = now - ChronoDuration::days(MAX_ITEM_AGE_DAYS) + ChronoDuration::hours(1);
        let just_outside = now - ChronoDuration::days(MAX_ITEM_AGE_DAYS) - ChronoDuration::hours(1);
        for (guid, p) in [("in", just_inside), ("out", just_outside)] {
            sqlx::query(
                "INSERT INTO feed_items (id, feed_id, guid, published_at) VALUES (?, 'f1', ?, ?)",
            )
            .bind(guid)
            .bind(guid)
            .bind(p.to_rfc3339())
            .execute(&pool)
            .await
            .unwrap();
        }
        prune_feed(&pool, "f1", now).await.unwrap();
        let left: Vec<String> = sqlx::query("SELECT guid FROM feed_items")
            .fetch_all(&pool)
            .await
            .unwrap()
            .iter()
            .map(|r| r.get("guid"))
            .collect();
        assert_eq!(left, ["in"]);
    }

    // ─── feed_items.language ─────────────────────────────────────────────────

    async fn language_of_item(pool: &SqlitePool, id: &str) -> Option<String> {
        sqlx::query("SELECT language FROM feed_items WHERE id = ?")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
            .get("language")
    }

    #[tokio::test]
    async fn store_items_writes_the_items_own_language_on_insert() {
        let pool = test_db().await;
        let mut it = item("g1", Some(Utc::now()));
        it.language = Some("de".into());
        store_items(&pool, "f1", &[it], &Validators::default())
            .await
            .unwrap();
        let id: String = sqlx::query("SELECT id FROM feed_items WHERE guid = 'g1'")
            .fetch_one(&pool)
            .await
            .unwrap()
            .get("id");
        assert_eq!(language_of_item(&pool, &id).await.as_deref(), Some("de"));
    }

    #[tokio::test]
    async fn a_refetch_fills_a_null_language_but_never_overwrites_one() {
        let pool = test_db().await;
        let now = Utc::now();
        let mut tagged = item("g1", Some(now));
        tagged.language = Some("de".into());
        store_items(&pool, "f1", &[tagged], &Validators::default())
            .await
            .unwrap();
        let id: String = sqlx::query("SELECT id FROM feed_items WHERE guid = 'g1'")
            .fetch_one(&pool)
            .await
            .unwrap()
            .get("id");

        // A later fetch with a different tag must not replace the stored one…
        let mut other = item("g1", Some(now));
        other.language = Some("en".into());
        store_items(&pool, "f1", &[other], &Validators::default())
            .await
            .unwrap();
        assert_eq!(language_of_item(&pool, &id).await.as_deref(), Some("de"));

        // …but a NULL (e.g. detected earlier by nothing) is filled from the tag.
        sqlx::query("UPDATE feed_items SET language = NULL WHERE id = ?")
            .bind(&id)
            .execute(&pool)
            .await
            .unwrap();
        let mut other_again = item("g1", Some(now));
        other_again.language = Some("en".into());
        store_items(&pool, "f1", &[other_again], &Validators::default())
            .await
            .unwrap();
        assert_eq!(language_of_item(&pool, &id).await.as_deref(), Some("en"));
    }

    #[tokio::test]
    async fn detection_maps_reliable_whatlang_results_to_iana_codes() {
        let pool = test_db().await;
        let mut german = item("de1", Some(Utc::now()));
        german.title = Some(
            "Die Bundesregierung hat einen neuen Beschluss gefasst, \
             und die Opposition kritisiert ihn als unzureichend."
                .into(),
        );
        store_items(&pool, "f1", &[german], &Validators::default())
            .await
            .unwrap();
        let id: String = sqlx::query("SELECT id FROM feed_items WHERE guid = 'de1'")
            .fetch_one(&pool)
            .await
            .unwrap()
            .get("id");

        detect_item_languages(&pool, "f1", &["de1".to_string()], None).await;
        assert_eq!(language_of_item(&pool, &id).await.as_deref(), Some("de"));
    }

    #[tokio::test]
    async fn detection_falls_back_to_the_feed_tag_and_leaves_the_rest_null() {
        let pool = test_db().await;
        // Too short and mixed to detect reliably.
        let mut undetectable = item("und", Some(Utc::now()));
        undetectable.title = Some("OK 404".into());
        let mut also = item("nul", Some(Utc::now()));
        also.title = Some("…".into());
        store_items(&pool, "f1", &[undetectable, also], &Validators::default())
            .await
            .unwrap();

        let both = ["nul".to_string(), "und".to_string()];
        detect_item_languages(&pool, "f1", &both, Some("fr")).await;
        let guids: Vec<(String, Option<String>)> =
            sqlx::query("SELECT guid, language FROM feed_items ORDER BY guid")
                .fetch_all(&pool)
                .await
                .unwrap()
                .iter()
                .map(|r| (r.get("guid"), r.get("language")))
                .collect();
        assert_eq!(
            guids,
            vec![
                ("nul".to_string(), Some("fr".to_string())),
                ("und".to_string(), Some("fr".to_string())),
            ]
        );

        // Without a feed tag they stay NULL for a later refresh to try again.
        sqlx::query("UPDATE feed_items SET language = NULL")
            .execute(&pool)
            .await
            .unwrap();
        detect_item_languages(&pool, "f1", &both, None).await;
        let n: i64 = sqlx::query("SELECT COUNT(*) AS n FROM feed_items WHERE language IS NOT NULL")
            .fetch_one(&pool)
            .await
            .unwrap()
            .get("n");
        assert_eq!(n, 0);
    }

    #[tokio::test]
    async fn detection_never_touches_an_item_that_already_has_a_language() {
        let pool = test_db().await;
        let mut it = item("keep", Some(Utc::now()));
        it.language = Some("ja".into());
        store_items(&pool, "f1", &[it], &Validators::default())
            .await
            .unwrap();
        let id: String = sqlx::query("SELECT id FROM feed_items WHERE guid = 'keep'")
            .fetch_one(&pool)
            .await
            .unwrap()
            .get("id");
        detect_item_languages(&pool, "f1", &["keep".to_string()], Some("fr")).await;
        assert_eq!(language_of_item(&pool, &id).await.as_deref(), Some("ja"));
    }

    #[tokio::test]
    async fn detection_only_scans_the_items_this_refresh_inserted() {
        let pool = test_db().await;
        // An old item with a NULL language from an earlier refresh: a later
        // refresh that inserted a different item must leave it alone.
        let mut old = item("old", Some(Utc::now()));
        old.title = Some(
            "Die Bundesregierung hat einen neuen Beschluss gefasst, \
             und die Opposition kritisiert ihn als unzureichend."
                .into(),
        );
        store_items(&pool, "f1", &[old], &Validators::default())
            .await
            .unwrap();
        let mut fresh = item("new", Some(Utc::now()));
        fresh.title = Some("OK 404".into());
        store_items(&pool, "f1", &[fresh], &Validators::default())
            .await
            .unwrap();

        // Only "new" was inserted by this refresh; "old" keeps its NULL.
        detect_item_languages(&pool, "f1", &["new".to_string()], Some("fr")).await;
        let rows: Vec<(String, Option<String>)> =
            sqlx::query("SELECT guid, language FROM feed_items ORDER BY guid")
                .fetch_all(&pool)
                .await
                .unwrap()
                .iter()
                .map(|r| (r.get("guid"), r.get("language")))
                .collect();
        assert_eq!(
            rows,
            vec![
                ("new".to_string(), Some("fr".to_string())),
                ("old".to_string(), None),
            ]
        );
    }

    #[tokio::test]
    async fn success_saves_validators_and_clears_errors() {
        let pool = test_db().await;
        mark_failed(&pool, "f1", "HTTP 500").await.unwrap();
        mark_failed(&pool, "f1", "HTTP 503").await.unwrap();
        let row = sqlx::query("SELECT last_error, error_count FROM feeds WHERE id = 'f1'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(
            row.get::<Option<String>, _>("last_error").as_deref(),
            Some("HTTP 503")
        );
        assert_eq!(row.get::<i64, _>("error_count"), 2);

        let validators = Validators {
            etag: Some("\"abc\"".into()),
            last_modified: Some("Tue, 01 Dec 2026 10:00:00 GMT".into()),
        };
        store_items(&pool, "f1", &[], &validators).await.unwrap();
        let row = sqlx::query(
            "SELECT etag, last_modified, last_error, error_count, last_fetched_at FROM feeds WHERE id = 'f1'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(
            row.get::<Option<String>, _>("etag").as_deref(),
            Some("\"abc\"")
        );
        assert!(row.get::<Option<String>, _>("last_modified").is_some());
        assert_eq!(row.get::<Option<String>, _>("last_error"), None);
        assert_eq!(row.get::<i64, _>("error_count"), 0);
        assert!(row.get::<Option<String>, _>("last_fetched_at").is_some());
    }
}
