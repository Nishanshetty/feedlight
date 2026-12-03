-- ─── feed fetch state ─────────────────────────────────────────────────────────
-- `last_modified` pairs with the existing `etag` column for conditional GETs
-- (If-None-Match / If-Modified-Since), so unchanged feeds answer 304.
-- `last_error` / `error_count` record the most recent refresh failure; both are
-- cleared on the next successful refresh.
ALTER TABLE feeds ADD COLUMN last_modified TEXT;
ALTER TABLE feeds ADD COLUMN last_error TEXT;
ALTER TABLE feeds ADD COLUMN error_count INTEGER NOT NULL DEFAULT 0;
