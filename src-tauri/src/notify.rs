//! macOS banner notifications for new articles found by a background refresh.
//!
//! One summary banner per refresh, never one per article, and only when the
//! user turned it on (`notify_new_articles` in the settings store, off by
//! default) and Feedlight isn't the focused window. Local only: no network.

use tauri::{AppHandle, Manager};
use tauri_plugin_notification::NotificationExt;
use tauri_plugin_store::StoreExt;

/// How many feed names the banner lists before "and N more".
const NAMED_FEEDS: usize = 2;

/// Title and body for a summary banner, or `None` when nothing is new.
/// `new_by_feed` is (feed title, new article count) per refreshed feed.
fn summary_text(new_by_feed: &[(String, usize)]) -> Option<(String, String)> {
    let mut feeds: Vec<&(String, usize)> = new_by_feed.iter().filter(|(_, n)| *n > 0).collect();
    let total: usize = feeds.iter().map(|(_, n)| n).sum();
    if total == 0 {
        return None;
    }
    // Busiest feeds first; stable, so ties keep refresh order.
    feeds.sort_by_key(|(_, n)| std::cmp::Reverse(*n));

    let title = if total == 1 {
        "1 new article".to_string()
    } else {
        format!("{total} new articles")
    };

    let names: Vec<&str> = feeds
        .iter()
        .take(NAMED_FEEDS)
        .map(|(name, _)| name.as_str())
        .collect();
    let rest = feeds.len().saturating_sub(NAMED_FEEDS);
    let body = match (names.as_slice(), rest) {
        ([one], _) => format!("From {one}"),
        ([a, b], 0) => format!("From {a} and {b}"),
        ([a, b], n) => format!("From {a}, {b} and {n} more"),
        _ => unreachable!("total > 0 means at least one feed"),
    };
    Some((title, body))
}

/// Banners interrupt, so only send one when asked to and when the user
/// isn't already looking at Feedlight.
fn should_notify(enabled: bool, window_focused: bool) -> bool {
    enabled && !window_focused
}

fn notifications_enabled(app: &AppHandle) -> bool {
    app.store("settings.json")
        .ok()
        .and_then(|s| s.get("notify_new_articles"))
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
}

fn main_window_focused(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .and_then(|w| w.is_focused().ok())
        .unwrap_or(false)
}

/// Called after a background or launch refresh (never the refresh button).
pub fn notify_new_articles(app: &AppHandle, new_by_feed: &[(String, usize)]) {
    if !should_notify(notifications_enabled(app), main_window_focused(app)) {
        return;
    }
    let Some((title, body)) = summary_text(new_by_feed) else {
        return;
    };
    if let Err(e) = app.notification().builder().title(title).body(body).show() {
        eprintln!("Notification failed: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feeds(list: &[(&str, usize)]) -> Vec<(String, usize)> {
        list.iter().map(|(n, c)| (n.to_string(), *c)).collect()
    }

    #[test]
    fn nothing_new_means_no_banner() {
        assert_eq!(summary_text(&[]), None);
        assert_eq!(summary_text(&feeds(&[("A", 0), ("B", 0)])), None);
    }

    #[test]
    fn one_article_is_singular() {
        let (title, body) = summary_text(&feeds(&[("Daring Fireball", 1)])).unwrap();
        assert_eq!(title, "1 new article");
        assert_eq!(body, "From Daring Fireball");
    }

    #[test]
    fn two_feeds_are_both_named() {
        let (title, body) = summary_text(&feeds(&[("A", 2), ("B", 3), ("Quiet", 0)])).unwrap();
        assert_eq!(title, "5 new articles");
        assert_eq!(body, "From B and A");
    }

    #[test]
    fn many_feeds_name_the_busiest_and_count_the_rest() {
        let (title, body) =
            summary_text(&feeds(&[("A", 1), ("B", 6), ("C", 2), ("D", 1), ("E", 2)])).unwrap();
        assert_eq!(title, "12 new articles");
        assert_eq!(body, "From B, C and 3 more");
    }

    #[test]
    fn only_notifies_when_enabled_and_in_the_background() {
        assert!(should_notify(true, false));
        assert!(!should_notify(true, true));
        assert!(!should_notify(false, false));
    }
}
