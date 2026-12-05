-- The weekly newsletter: numbered issues, each a list of articles the user
-- picked while reading, with a one-line public comment.

CREATE TABLE IF NOT EXISTS newsletter_issues (
  id           TEXT PRIMARY KEY,
  number       INTEGER NOT NULL UNIQUE,
  title        TEXT NOT NULL DEFAULT '',
  intro        TEXT NOT NULL DEFAULT '',
  status       TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published')),
  created_at   TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
  published_at TEXT
);

-- At most one draft at a time.
CREATE UNIQUE INDEX IF NOT EXISTS idx_newsletter_one_draft
  ON newsletter_issues (status) WHERE status = 'draft';

-- title, link and source are a snapshot taken when the article is picked, so a
-- published issue stays intact after the crawler prunes the article or the
-- user unsubscribes from its feed (item_id then becomes NULL).
CREATE TABLE IF NOT EXISTS newsletter_picks (
  id        TEXT PRIMARY KEY,
  issue_id  TEXT NOT NULL REFERENCES newsletter_issues (id) ON DELETE CASCADE,
  item_id   TEXT REFERENCES feed_items (id) ON DELETE SET NULL,
  position  INTEGER NOT NULL DEFAULT 0,
  featured  INTEGER NOT NULL DEFAULT 0,
  comment   TEXT NOT NULL DEFAULT '',
  quote     TEXT,
  title     TEXT,
  link      TEXT,
  source    TEXT,
  added_at  TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
  UNIQUE (issue_id, item_id)
);

CREATE INDEX IF NOT EXISTS idx_newsletter_picks_issue ON newsletter_picks (issue_id, position);
CREATE INDEX IF NOT EXISTS idx_newsletter_picks_item ON newsletter_picks (item_id);
