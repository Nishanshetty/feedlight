//! SQLite schema migrations, applied by `tauri-plugin-sql` at startup.
//!
//! Append-only: never edit, rename or delete a migration that has shipped
//! (CI's "Migration guard" job fails if you do). Add a new numbered file
//! instead, and never reuse a version number. See the migrations section of
//! docs/ARCHITECTURE.md.

use tauri_plugin_sql::{Migration, MigrationKind};

pub fn all() -> Vec<Migration> {
    // Version 2 intentionally skipped: it was a one-off cleanup applied
    // manually, never a registered migration.
    vec![
        Migration {
            version: 1,
            description: "initial_schema",
            sql: include_str!("../migrations/001_initial.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 3,
            description: "read_progress",
            sql: include_str!("../migrations/003_read_progress.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 4,
            description: "highlights",
            sql: include_str!("../migrations/004_highlights.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 5,
            description: "takeaways",
            sql: include_str!("../migrations/005_takeaways.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 6,
            description: "tags",
            sql: include_str!("../migrations/006_tags.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 7,
            description: "feed_fetch_state",
            sql: include_str!("../migrations/007_feed_fetch_state.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 8,
            description: "starred_at",
            sql: include_str!("../migrations/008_starred_at.sql"),
            kind: MigrationKind::Up,
        },
        Migration {
            version: 9,
            description: "newsletter_issues",
            sql: include_str!("../migrations/009_newsletter_issues.sql"),
            kind: MigrationKind::Up,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// Versions taken from the `NNN_name.sql` files on disk.
    fn file_versions() -> BTreeSet<i64> {
        let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/migrations");
        std::fs::read_dir(dir)
            .expect("read migrations dir")
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| name.ends_with(".sql"))
            .map(|name| {
                let prefix = name.split('_').next().unwrap();
                prefix
                    .parse()
                    .unwrap_or_else(|_| panic!("{name}: expected a NNN_name.sql file name"))
            })
            .collect()
    }

    #[test]
    fn versions_are_unique_and_increasing() {
        let versions: Vec<i64> = all().iter().map(|m| m.version).collect();
        for pair in versions.windows(2) {
            assert!(
                pair[0] < pair[1],
                "migration versions must be unique and increasing, got {} then {}; \
                 never reuse a version number",
                pair[0],
                pair[1]
            );
        }
    }

    #[test]
    fn every_file_is_registered_and_every_registration_has_a_file() {
        let registered: BTreeSet<i64> = all().iter().map(|m| m.version).collect();
        let on_disk = file_versions();
        assert_eq!(
            registered, on_disk,
            "migrations registered in migrations.rs must match the .sql files in \
             src-tauri/migrations/"
        );
    }

    #[tokio::test]
    async fn all_migrations_apply_to_an_empty_database() {
        use sqlx::sqlite::SqlitePoolOptions;
        use sqlx::Row;

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .expect("open in-memory database");

        for m in all() {
            sqlx::raw_sql(m.sql)
                .execute(&pool)
                .await
                .unwrap_or_else(|e| {
                    panic!("migration {} ({}) failed: {e}", m.version, m.description)
                });
        }

        let tables: BTreeSet<String> =
            sqlx::query("SELECT name FROM sqlite_master WHERE type = 'table'")
                .fetch_all(&pool)
                .await
                .unwrap()
                .iter()
                .map(|row| row.get::<String, _>("name"))
                .collect();
        for expected in [
            "feeds",
            "feed_items",
            "subscriptions",
            "item_states",
            "highlights",
            "item_content",
            "item_takeaways",
            "tags",
            "item_tags",
            "feed_default_tags",
        ] {
            assert!(
                tables.contains(expected),
                "table {expected} missing after migrations"
            );
        }

        let has_read_progress: bool = sqlx::query_scalar(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('item_states') WHERE name = 'read_progress'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(
            has_read_progress,
            "item_states.read_progress missing after migrations"
        );
    }

    /// 008 dates existing saves from their last state change and leaves
    /// unsaved items without a save date.
    #[tokio::test]
    async fn starred_at_is_backfilled_for_items_saved_before_it_existed() {
        use sqlx::sqlite::SqlitePoolOptions;
        use sqlx::Row;

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect("sqlite::memory:")
            .await
            .unwrap();
        let (before, after): (Vec<_>, Vec<_>) = all().into_iter().partition(|m| m.version < 8);
        for m in before {
            sqlx::raw_sql(m.sql).execute(&pool).await.unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO feeds (id, url) VALUES ('f', 'https://x.example/feed');
             INSERT INTO feed_items (id, feed_id, guid) VALUES ('saved', 'f', 'a'), ('plain', 'f', 'b');
             INSERT INTO item_states (item_id, is_starred, updated_at) VALUES
               ('saved', 1, '2026-11-01T10:00:00Z'), ('plain', 0, '2026-11-02T10:00:00Z');",
        )
        .execute(&pool)
        .await
        .unwrap();
        for m in after {
            sqlx::raw_sql(m.sql).execute(&pool).await.unwrap();
        }

        let rows = sqlx::query("SELECT item_id, starred_at FROM item_states ORDER BY item_id")
            .fetch_all(&pool)
            .await
            .unwrap();
        let got: Vec<(String, Option<String>)> = rows
            .iter()
            .map(|r| (r.get("item_id"), r.get("starred_at")))
            .collect();
        assert_eq!(
            got,
            [
                ("plain".to_string(), None),
                (
                    "saved".to_string(),
                    Some("2026-11-01T10:00:00Z".to_string())
                ),
            ]
        );
    }

    /// 009: one draft at a time, and a pick keeps its snapshot when the
    /// article itself is deleted (pruned, or its feed unsubscribed).
    #[tokio::test]
    async fn newsletter_picks_survive_their_article_and_drafts_are_unique() {
        use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
        use sqlx::Row;
        use std::str::FromStr;

        let opts = SqliteConnectOptions::from_str("sqlite::memory:")
            .unwrap()
            .foreign_keys(true);
        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(opts)
            .await
            .unwrap();
        for m in all() {
            sqlx::raw_sql(m.sql).execute(&pool).await.unwrap();
        }
        sqlx::raw_sql(
            "INSERT INTO feeds (id, url) VALUES ('f', 'https://x.example/feed');
             INSERT INTO feed_items (id, feed_id, guid) VALUES ('i', 'f', 'g');
             INSERT INTO newsletter_issues (id, number) VALUES ('d1', 1);
             INSERT INTO newsletter_picks (id, issue_id, item_id, title, link, source)
               VALUES ('p', 'd1', 'i', 'A title', 'https://x.example/a', 'X');",
        )
        .execute(&pool)
        .await
        .unwrap();

        let second_draft =
            sqlx::query("INSERT INTO newsletter_issues (id, number) VALUES ('d2', 2)")
                .execute(&pool)
                .await;
        assert!(second_draft.is_err(), "only one draft may exist");
        sqlx::query("UPDATE newsletter_issues SET status = 'published' WHERE id = 'd1'")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO newsletter_issues (id, number) VALUES ('d2', 2)")
            .execute(&pool)
            .await
            .expect("a new draft once the old one is published");

        sqlx::query("DELETE FROM feeds WHERE id = 'f'")
            .execute(&pool)
            .await
            .unwrap();
        let row = sqlx::query("SELECT item_id, title, link FROM newsletter_picks WHERE id = 'p'")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(row.get::<Option<String>, _>("item_id"), None);
        assert_eq!(row.get::<String, _>("title"), "A title");
        assert_eq!(row.get::<String, _>("link"), "https://x.example/a");

        sqlx::query("DELETE FROM newsletter_issues WHERE id = 'd1'")
            .execute(&pool)
            .await
            .unwrap();
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM newsletter_picks")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 0, "picks go with their issue");
    }
}
