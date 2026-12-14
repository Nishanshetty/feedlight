-- Per-article language (IANA base code when detected, declared tag when the
-- feed or item carries one). Filled by the crawler: item/feed tags on insert,
-- whatlang detection in the background while only the value is still NULL.
ALTER TABLE feed_items ADD COLUMN language TEXT;
