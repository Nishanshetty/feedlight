-- When an item was saved (starred). item_states.updated_at changes on every
-- state change (reading, scroll progress), so it can't tell "saved this week"
-- apart from "saved long ago, reopened this week". Used by the weekly
-- newsletter. NULL while the item isn't saved.
ALTER TABLE item_states ADD COLUMN starred_at TEXT;

-- Items saved before this column existed: their last state change is the best
-- guess available.
UPDATE item_states SET starred_at = updated_at WHERE is_starred = 1;
