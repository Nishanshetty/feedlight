# Feedlight — Architecture

Developer reference for how Feedlight is put together. Generated from the code; if
something here disagrees with the source, the source wins — please update this doc.

- [Overview](#overview)
- [Tech stack](#tech-stack)
- [Process & data flow](#process--data-flow)
- [Database](#database)
- [Rust backend](#rust-backend)
- [Frontend](#frontend)
- [Feature → code map](#feature--code-map)
- [Settings & secrets](#settings--secrets)

---

## Overview

Feedlight is a **local-first desktop RSS/Atom reader** built with Tauri 2. There is
no server and no account — all data lives in a local SQLite database on the user's
machine, and the app works offline.

The defining architectural split:

- **Rust owns the network and the OS.** Feed fetching, article HTML fetching,
  text-to-speech, AI provider calls, and credential storage all run in Rust. This is
  deliberate: routing network calls through Rust sidesteps the WebView's CORS/CSP
  restrictions and keeps API keys out of the renderer.
- **JavaScript owns the UI and content extraction.** The React frontend renders
  everything and runs Mozilla Readability (the Firefox Reader View engine) on the
  raw HTML that Rust fetches.

The two halves talk over Tauri's IPC: the frontend `invoke()`s Rust **commands**,
and the background crawler pushes a Tauri **event** back to the frontend.

---

## Tech stack

| Layer | Tech |
|-------|------|
| Shell | [Tauri 2](https://tauri.app) (macOS; universal arm64 + x86_64) |
| Frontend | React 19, TypeScript, Vite 7, Tailwind 3 |
| Routing | TanStack Router ([src/routeTree.ts](../src/routeTree.ts)) |
| DB | SQLite via `tauri-plugin-sql` |
| Prefs | `tauri-plugin-store` (`settings.json`) |
| Updates | `tauri-plugin-updater` + `tauri-plugin-process` (see `src/lib/updater.ts`, `docs/RELEASING.md`) |
| Secrets | OS keychain via `security-framework` |
| Feed parsing | `feed-rs` (Rust) |
| Article extraction | `@mozilla/readability` + `dompurify` (JS) |
| HTTP | `reqwest` (Rust) |
| MCP server | `rmcp` (Rust), in the separate `feedlight-mcp` crate |

---

## Process & data flow

```
┌─────────────────────────── WebView (React) ───────────────────────────┐
│  components / pages → src/lib/db.ts ─────────┐                         │
│                       src/lib/settings.ts ───┤  invoke()  (IPC)        │
└──────────────────────────────────────────────┼────────────────────────┘
                                                ▼
┌─────────────────────────────── Rust (Tauri) ───────────────────────────┐
│  commands/*  ──►  reqwest / Readability-input / Google TTS / AI providers│
│  crawler.rs  ──►  SQLite (feed_items)  ──►  emit "feedlight://feeds-     │
│                                              refreshed"  ──► frontend    │
│  tauri-plugin-sql  ◄──────────────────────────  src/lib/db.ts queries   │
└─────────────────────────────────────────────────────────────────────────┘
```

- **Frontend → Rust:** the UI calls Tauri commands with `invoke()`. SQLite is
  accessed directly from the frontend through `tauri-plugin-sql` in
  [src/lib/db.ts](../src/lib/db.ts) — the crawler is the only place Rust writes the DB.
- **Background crawler:** a Rust `tokio` task ([src-tauri/src/crawler.rs](../src-tauri/src/crawler.rs))
  refreshes subscribed feeds on the user's schedule (every hour by default, or once
  a day at a set time), at launch, and after a missed check when the Mac wakes;
  writes new `feed_items`, prunes old ones, and emits `feedlight://feeds-refreshed`.
- **Rust → Frontend:** [src/lib/hooks/use-feed-refresh.ts](../src/lib/hooks/use-feed-refresh.ts)
  listens for that event and refreshes the timeline/sidebar. The crawler also emits
  `feedlight://refresh-status` (`{ running }`) when any refresh starts and ends;
  [use-refresh-status.ts](../src/lib/hooks/use-refresh-status.ts) follows it (seeded
  by the `is_refreshing` command) to show "Syncing…".

---

## Database

SQLite, managed by `tauri-plugin-sql`. Migrations live in
[src-tauri/migrations/](../src-tauri/migrations/) and are registered (with version
numbers) in [src-tauri/src/lib.rs](../src-tauri/src/lib.rs). TypeScript row shapes
are in [src/types/database.ts](../src/types/database.ts); all queries are in
[src/lib/db.ts](../src/lib/db.ts).

### Tables

**`feeds`** — one row per feed source.
`id` (PK), `url` (UNIQUE), `title`, `site_url`, `last_fetched_at`, `etag`,
`last_modified` (cache validators for conditional GETs), `last_error` /
`error_count` (latest refresh failure; cleared on success), `fetch_interval`
(default 900s, unused by the crawler), `created_at`.

**`subscriptions`** — which feeds the user follows, and their folder. Single-user.
`id` (PK), `feed_id` (UNIQUE → feeds, cascade), `folder` (nullable), `created_at`.
A feed only appears in the sidebar/analytics if it has a subscription row.

**`feed_items`** — individual articles.
`id` (PK), `feed_id` (→ feeds, cascade), `title`, `link`, `content`,
`published_at`, `guid`, `content_hash`, `author`, `thumbnail_url`, `created_at`.
UNIQUE `(feed_id, guid)` — the crawler upserts on this.

**`item_states`** — per-item user state (single-user; booleans are 0/1 INTEGERs).
`item_id` (PK → feed_items, cascade), `is_read`, `is_saved`, `is_starred`,
`read_progress` (REAL 0..1), `updated_at`, `starred_at` (when the item was saved;
NULL while unsaved. Set by `upsertItemState` only when `is_starred` turns on, since
`updated_at` changes on every read and scroll).

**`item_content`** — archived extracted article (JSON: title/byline/siteName/content).
`item_id` (PK → feed_items, cascade), `content_json`, `archived_at`. Written when an
item is highlighted or saved, so highlight anchors resolve against stable text and
saved/offline reads open instantly.

**`highlights`** — text-quote-anchored highlights (W3C style: quote + surrounding context).
`id` (PK), `item_id` (→ feed_items, cascade), `quote`, `prefix`, `suffix`, `note`,
`created_at`.

**`item_takeaways`** — cache of the reader's AI key points so they aren't regenerated per open.
`item_id` (PK → feed_items, cascade), `takeaways_json`, `model`, `created_at`. A
model change invalidates the cache (the client regenerates).

**`newsletter_issues`** — weekly newsletter issues. `id` (PK), `number` (UNIQUE, 1, 2,
3…), `title`, `intro`, `status` (`draft` | `published`), `created_at`, `published_at`. A
partial unique index allows only one `draft`.

**`newsletter_picks`** — articles picked for an issue. `id` (PK), `issue_id` (→ issues,
cascade), `item_id` (→ feed_items, **SET NULL**), `position`, `featured`, `comment` (the
user's public one-liner), `quote` (one highlight, optional), and a snapshot of `title`,
`link`, `source` taken when picked, so published issues survive pruning and
unsubscribing. UNIQUE `(issue_id, item_id)`.

### Migrations

| Version | File | Adds |
|---------|------|------|
| 1 | `001_initial.sql` | `feeds`, `feed_items`, `subscriptions`, `item_states` |
| 2 | _(skipped)_ | a one-off manual cleanup, never registered |
| 3 | `003_read_progress.sql` | `item_states.read_progress` column |
| 4 | `004_highlights.sql` | `highlights`, `item_content` |
| 5 | `005_takeaways.sql` | `item_takeaways` |
| 6 | `006_tags.sql` | `tags`, `item_tags`, `feed_default_tags` |
| 7 | `007_feed_fetch_state.sql` | `feeds.last_modified`, `feeds.last_error`, `feeds.error_count` |
| 8 | `008_starred_at.sql` | `item_states.starred_at`, backfilled from `updated_at` for saved items |
| 9 | `009_newsletter_issues.sql` | `newsletter_issues`, `newsletter_picks` |

Migrations are registered in `src-tauri/src/migrations.rs`. Its tests check that
versions are unique and increasing, that every `.sql` file is registered, and that
the full set applies to an empty database. On PRs, CI's **Migration guard** job
fails if a shipped migration file is modified, renamed or deleted: add a new one
instead.

> **Gotcha:** running the app applies registered migrations to the dev DB
> immediately. Reverting a migration file does **not** un-apply it, and the next
> migration that reuses a version number is silently skipped. When reverting, check
> `_sqlx_migrations` or burn the version number. Next free version is **10**.

### Conventions

- **Saved = `is_starred`.** The UI "Saved" view is backed by the `is_starred` flag
  (the column name predates the rename). `is_saved` exists but is currently unused.
- **Reserved `__saved__` feed.** External articles saved from the reader (⌘L) are
  stored as `feed_items` under a reserved, never-subscribed feed with id `__saved__`
  (url `feedlight://saved`). Because it has no subscription row, it stays out of the
  sidebar feed list, analytics, and unread counts, while reusing `item_states` and
  `item_content`. Created lazily via `INSERT OR IGNORE`.

---

## Rust backend

Entry point [src-tauri/src/lib.rs](../src-tauri/src/lib.rs): registers SQL migrations
(listed in [migrations.rs](../src-tauri/src/migrations.rs)), spawns the crawler, installs macOS hardening, and wires the command handler.

### Commands (`invoke` targets)

Grouped by module under [src-tauri/src/commands/](../src-tauri/src/commands/):

| Module | Commands | Purpose |
|--------|----------|---------|
| `credentials` | `get_credential`, `set_credential` | OS keychain access (service `app.feedlight`) |
| `feed` | `fetch_feed`, `resolve_youtube_handle` | RSS/Atom fetch + autodiscovery; YouTube `@handle` → channel |
| `extract` | `fetch_article_html`, `fetch_image_base64` | Fetch raw HTML for Readability; inline images past CSP |
| `tts` | `synthesize_speech`, `list_tts_voices` | Google Cloud TTS (REST, user API key) |
| `ai` | `list_local_models`, `check_gemini`, `chat_article`, `suggest_questions`, `key_takeaways`, `generate_digest`, `newsletter_intro`, `generate_discover_queries` | Prompts in `ai/mod.rs`; transport per backend (`ai/ollama.rs`, `ai/openai.rs`, `ai/gemini.rs`) behind `ai/provider.rs`. `provider::context_tokens` looks up the model's context window once per launch (Ollama `/api/show`, llama.cpp `n_ctx`); every Ollama request sends it as `num_ctx` |
| `mcp` | `mcp_server_info` | Path and arguments of the bundled `feedlight-mcp` binary, for the setup snippets in Settings → Integrations |
| `video` | `open_video_window` | Open a YouTube watch page top-level in its own window |
| `export` | `sync_note`, `find_note` | Create/update one Obsidian note per article. Rewrites only Feedlight's frontmatter keys and the text between `<!-- feedlight:start/end -->`; finds notes again by `feedlight_id`; never deletes |

### Other Rust modules

- [crawler.rs](../src-tauri/src/crawler.rs) — `run_crawler` (background loop) and
  `refresh_feeds_now` (manual refresh command).
  - **Schedule:** settings `refresh_interval_secs` (`0` = manual only, default 3600)
    and optional `refresh_daily_at` (`"HH:MM"`, local time). The loop checks every
    minute against the wall clock (`is_refresh_due`), so it catches up after sleep;
    it also refreshes at launch unless the last refresh was under 5 minutes ago.
    It waits for schema version 7, since the frontend applies migrations.
  - **Fetching:** up to 6 feeds at once, with `If-None-Match` / `If-Modified-Since`
    (a 304 only updates `last_fetched_at`). Failures go to `feeds.last_error`.
  - **HTTPS upgrade:** an `http://` feed is first tried at its `https://` address,
    once per launch per feed (`HTTPS_TRIED`), with a 10 s timeout and a client that
    refuses redirects back to `http://`. If that returns a valid feed (or a 304),
    `upgrade_feed_url` switches `feeds.url` in place, keeping the feed id and its
    items, stars and highlights. It's skipped if another feed already has that
    address. Otherwise the feed is fetched over `http://` as before.
  - **Storing:** one transaction per feed; only the items pruning would keep are
    inserted (`items_to_keep`), then prunes (keeps newest N / drops > max age, but
    never starred or highlighted).
  - A `RefreshState` lock keeps refreshes from overlapping. Emits
    `feedlight://refresh-status` at start and end, and `feedlight://feeds-refreshed`
    with the result; `is_refreshing` reports whether one is running.
- [notify.rs](../src-tauri/src/notify.rs) — new-article banners via
  `tauri-plugin-notification`. After a background or launch refresh (never the
  refresh button), sends one summary ("12 new articles / From A, B and 3 more") when
  `notify_new_articles` is on (default off) and the main window isn't focused.
  Local only. In dev builds the plugin sends as `com.apple.Terminal` (no bundle),
  and macOS shows no banner for the frontmost app, so test from the background.
- [crates/feedlight-mcp/](../src-tauri/crates/feedlight-mcp/) — a separate crate
  (Cargo workspace member) that builds the `feedlight-mcp` binary: a **read-only MCP
  server over stdio** for AI assistants (Claude Desktop, Claude Code, …). The
  assistant starts it, not the app, so it works while Feedlight is closed.
  - Ships in `Feedlight.app/Contents/MacOS/` via `bundle.externalBin`.
    [scripts/build-mcp.sh](../scripts/build-mcp.sh) builds it into
    `src-tauri/binaries/feedlight-mcp-<target-triple>` (universal via `lipo`) from
    `beforeBuildCommand` / `beforeDevCommand`. The app crate's build script fails if
    that file is missing, so run `npm run build:mcp` once on a fresh checkout before
    `cargo test` (CI does).
  - Opens `feedlight.db` with `mode=ro` and a 5 s busy timeout, and requires schema
    version 6. Tools: `list_feeds`, `search_articles`, `get_recent`, `get_saved`,
    `get_article`, `get_highlights`, `list_tags`. Search is `LIKE` over title, feed
    content and archived content.
  - **Feed articles only.** Every query excludes the `__saved__` feed
    (`FEED_ARTICLE_SQL`): pages and PDFs opened with ⌘L, their highlights, and their
    tag counts are never shared, since they can be personal files. Links that aren't
    http(s) are dropped (`web_link`). "Saved" means `is_starred` (`is_saved` is
    never written).
  - Lists are paged (`limit` 1–100, `offset`; results carry `has_more` and
    `next_offset`) and show each link once, merging read/saved state across feeds
    that carry the same post. The kept copy is the one with the user's state, else
    the one from the feed followed first (`subscriptions.created_at`), so the same
    feed wins every time; write tools (v2) should update every copy. Per-feed unread
    counts aren't deduplicated; `list_feeds` marks sharing feeds in `overlaps_with`.
    Tag filters and `list_tags` merge spellings that differ only in case, hyphens, underscores or spaces (`fold_tag`); `list_tags` hides
    unused tags by default. Bad input (limit out of range, empty query, `since` not
    before `until`, unknown feed, tag or article) returns an error, not an empty list.
  - Answers only while the `mcp_enabled` setting is on; it re-reads `settings.json`
    on every call. `get_article` returns at most
    100K characters per call (`max_chars` 500–100,000) and pages with
    `offset_chars` / `next_offset_chars`. Descriptions of every tool that returns
    feed text say it's untrusted third-party content. `--profile dev` reads the dev
    build's data folder.
  - Its tests build a database from the real `src-tauri/migrations/*.sql`, so a
    schema change that breaks a query fails CI.
- [macos.rs](../src-tauri/src/macos.rs) — macOS-only hardening for the wake-from-sleep
  AppKit crash: logs uncaught `NSException`s (name + reason) to
  `app_data_dir/crash.log` and hardens window handling.

---

## Frontend

### `src/lib`

| File | Responsibility |
|------|----------------|
| [db.ts](../src/lib/db.ts) | All SQLite queries (timeline, item state, feeds, highlights, saved, takeaways cache, analytics, digest, newsletter) |
| [settings.ts](../src/lib/settings.ts) | Preferences (store) + secrets (keychain) accessors |
| [analytics.ts](../src/lib/analytics.ts) | Classifies feeds (noisy / ignored / dead) for the dashboard |
| [opml.ts](../src/lib/opml.ts) | OPML import/export (client-side XML) |
| [theme.ts](../src/lib/theme.ts) | App light/dark/system theme |
| [date-range.ts](../src/lib/date-range.ts) | Timeline date-range filters |
| [highlight-anchor.ts](../src/lib/highlight-anchor.ts) | Text-quote anchoring/re-anchoring for highlights |
| [obsidian-note.ts](../src/lib/obsidian-note.ts) | Builds a note's frontmatter and managed markdown (also used by the "Copy" buttons) |
| [newsletter.ts](../src/lib/newsletter.ts) | Weekly newsletter types and pure, tested helpers: what may be shared (`isShareable`), a pick's source (`pickSource`), default issue title, where suggestions start (the last published issue), featured/rest ordering, move up/down, and the Markdown builder |
| [app-events.ts](../src/lib/app-events.ts) | Window events so views stay in step: `announceSaved` / `onSavedChange` (reader, timeline, Saved view) and `announceIssueChanged` / `onIssueChange` (reader, Newsletter view, sidebar pick count) |
| [obsidian-sync.ts](../src/lib/obsidian-sync.ts) | Automatic Obsidian sync: on when a vault folder is set; covers saved or highlighted items; `queueObsidianSync` debounces per item |
| [hooks/use-feed-refresh.ts](../src/lib/hooks/use-feed-refresh.ts) | Subscribes to `feedlight://feeds-refreshed` |
| [hooks/use-refresh-status.ts](../src/lib/hooks/use-refresh-status.ts) | Whether a refresh is running (`is_refreshing` + `feedlight://refresh-status`) |
| [hooks/use-dock-badge.ts](../src/lib/hooks/use-dock-badge.ts) | Dock icon unread badge (`setBadgeCount`), fed by `SidebarContent`; `dock_badge` setting, default on |
| [hooks/use-keyboard-shortcuts.ts](../src/lib/hooks/use-keyboard-shortcuts.ts) | Global keyboard shortcuts |

### Pages & routing

TanStack Router. [RootLayout](../src/pages/RootLayout.tsx) wraps
[HomePage](../src/pages/HomePage.tsx) (the main shell, which switches between the
timeline and the Saved/Highlights/Digest/Newsletter/Discover/Analytics views),
[SettingsPage](../src/pages/SettingsPage.tsx), and [AnalyticsPage](../src/pages/AnalyticsPage.tsx).

### Key components

[AppShell](../src/components/AppShell.tsx) (header + sidebar + main, ⌘L read-URL),
[SidebarContent](../src/components/SidebarContent.tsx) / [SidebarNav](../src/components/SidebarNav.tsx),
[Timeline](../src/components/Timeline.tsx) → [TimelineList](../src/components/TimelineList.tsx) → [FeedItemCard](../src/components/FeedItemCard.tsx),
[ArticlePane](../src/components/ArticlePane.tsx) (reader: extraction, TTS, AI, highlights, save (feed articles star the item and archive its text; ⌘L pages become Saved items), minimize, YouTube window),
plus [SavedView](../src/components/SavedView.tsx), [HighlightsView](../src/components/HighlightsView.tsx),
[DigestView](../src/components/DigestView.tsx), [NewsletterView](../src/components/NewsletterView.tsx), [DiscoverView](../src/components/DiscoverView.tsx),
[AnalyticsDashboard](../src/components/AnalyticsDashboard.tsx), [AddFeedForm](../src/components/AddFeedForm.tsx),
[OpmlControls](../src/components/OpmlControls.tsx), [ReadUrlModal](../src/components/ReadUrlModal.tsx),
[ShortcutsModal](../src/components/ShortcutsModal.tsx).

---

## Feature → code map

| Feature | Frontend | Backend |
|---------|----------|---------|
| Subscribe / autodiscover | `AddFeedForm`, `db.addFeed` | `feed::fetch_feed` |
| YouTube channels | `AddFeedForm` | `feed::resolve_youtube_handle` |
| Timeline / search / density | `Timeline`, `TimelineList`, `FeedItemCard` | — (reads via `db.ts`) |
| Background refresh | `use-feed-refresh` | `crawler` + `feedlight://feeds-refreshed` |
| Notifications | `use-dock-badge`, `NotificationsSection` in `SettingsPage` | `notify` (called from `crawler::run_crawler`) |
| Reader / extraction | `ArticlePane` | `extract::fetch_article_html`, `fetch_image_base64` |
| Resume reading | `ArticlePane` scroll → `item_states.read_progress` | — |
| Text-to-speech | `ArticlePane` (system) | `tts::synthesize_speech`, `list_tts_voices` (google) |
| AI key points / chat / discover | `ArticlePane`, `DiscoverView`, `DigestView` | `ai::*` |
| Weekly newsletter | "Add to issue" in `ArticlePane` (`IssueButton`); `NewsletterView` (draft, picks, suggestions, preview, copy as rich text / Markdown, publish, past issues); `newsletter.ts`; issue functions in `db.ts` (feed articles and ⌘L web pages, never PDFs or other local files: `isShareable`; a ⌘L page is saved first when added; its source is the site's domain via `pickSource`; suggestions are saves since `starred_at` or highlights since the last published issue) | `ai::newsletter_intro` (optional intro from the picks' one-liners) |
| Highlights | `ArticlePane`, `HighlightsView`, `highlight-anchor` | — |
| Obsidian sync | `obsidian-sync`, `obsidian-note`; triggers in `ArticlePane`, `HighlightsView`, `TimelineList`; backfill in `SettingsPage` | `export::sync_note`, `export::find_note` |
| Saved (feed items + external) | `SavedView`, `ArticlePane`, `db` (`__saved__` feed) | — |
| YouTube playback | `ArticlePane` | `video::open_video_window` |
| OPML | `OpmlControls`, `opml.ts` | — |
| Analytics | `AnalyticsDashboard`, `analytics.ts` | — |
| Settings / keys | `SettingsPage`, `settings.ts` | `credentials::*` |
| AI assistants (MCP) | `IntegrationsSection` in `SettingsPage`, `mcp.ts` | `mcp::mcp_server_info`; `crates/feedlight-mcp` |

---

## Settings & secrets

Two stores, by sensitivity:

- **Preferences** → `tauri-plugin-store` (`settings.json` in the app data dir), via
  [src/lib/settings.ts](../src/lib/settings.ts): `tts_engine` (`system` | `google`),
  `tts_voice`, `tts_voice_lang`, `app_theme`, `obsidian_vault_path`, `ai_enabled`,
  `ai_provider`, `ai_local_protocol`, `local_api_url`, `local_model`, `gemini_model`,
  `mcp_enabled` (also read by `feedlight-mcp`). (Four
  of these were `ollama_*` while the Local provider could only mean Ollama: `ollama_enabled`,
  `ollama_url`, `ollama_model`, and the `ai_provider` value `ollama`. Each is read from its
  old name as a fallback and written under the new one on the next save, so existing installs
  upgrade cleanly.)
- **Secrets** → OS keychain (service `app.feedlight`) via the `credentials` commands:
  `youtube_api_key`, `gcp_tts_api_key`, `gemini_api_key`, `local_ai_api_key`. These never
  touch the plaintext store, and provider commands read them in Rust rather than
  accepting them over IPC (`credentials::read_secret`). `local_ai_api_key` was
  `ollama_api_key` while Local could only mean Ollama and a key was offered for it too;
  `read_secret_renamed` moves an existing key forward on the first read, on both sides.

AI is **off by default** and enabled from Settings, which also picks the provider.
The **Local** provider stays on your machine and speaks one of two protocols
(`ai_local_protocol`): **Ollama** (`/api/tags`, `/api/chat`, `/api/generate`) or
**OpenAI-compatible** (`/v1/models`, `/v1/chat/completions` — llama.cpp's server,
vLLM, LM Studio, OpenRouter, Ollama's own `/v1` shim). `local_api_url` is the base URL
for either. Only the OpenAI protocol has a bearer token: `local_ai_api_key` is read by
`openai.rs` alone, absent means no `Authorization` header, and Settings shows the API key
field only when that protocol is selected. Ollama's own API has no notion of a key, so
`ollama.rs` never reads the stored one — a token left over from the other protocol sits in
the keychain unused until it is selected again.
Choosing **Gemini** sends article text to Google's API under the user's own
key — the trade-off is stated in the Settings panel.
