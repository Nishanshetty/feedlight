//! Keeps one Obsidian note per article in a folder the user chose.
//!
//! Feedlight owns two parts of a note: the frontmatter keys it writes, and the
//! text between [`START_MARKER`] and [`END_MARKER`]. Everything else (the
//! user's own frontmatter keys and writing) is left as it is. Notes are found
//! again by the `feedlight_id` frontmatter key, so two articles with the same
//! title get `Title.md` and `Title (2).md`, and a user's own file that happens
//! to share a title is never overwritten.

use std::fs;
use std::path::{Path, PathBuf};

const START_MARKER: &str = "<!-- feedlight:start -->";
const END_MARKER: &str = "<!-- feedlight:end -->";
const ID_KEY: &str = "feedlight_id";
/// How many `Title (n).md` names to try before giving up.
const MAX_SUFFIX: usize = 50;

fn sanitize_filename(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                ' '
            } else {
                c
            }
        })
        .collect();
    let trimmed = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let truncated: String = trimmed.chars().take(120).collect();
    if truncated.is_empty() {
        "Untitled".to_string()
    } else {
        truncated
    }
}

/// Splits a note into its frontmatter lines (without the `---` fences) and the
/// rest. A note without frontmatter returns `None` and the whole text.
fn split_frontmatter(text: &str) -> (Option<Vec<&str>>, &str) {
    // Walk line by line keeping byte offsets, so the rest of the note is
    // returned exactly as written (trailing newline included).
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next() else {
        return (None, text);
    };
    if first.trim_end() != "---" {
        return (None, text);
    }
    let mut offset = first.len();
    let mut fm = Vec::new();
    for line in lines {
        offset += line.len();
        let line = line.trim_end_matches(['\n', '\r']);
        if line.trim_end() == "---" {
            return (Some(fm), &text[offset..]);
        }
        fm.push(line);
    }
    // No closing fence: not frontmatter after all.
    (None, text)
}

/// The top-level key a frontmatter line starts, if it starts one. Indented
/// lines and `- item` lines continue the previous key.
fn top_level_key(line: &str) -> Option<&str> {
    if line.starts_with([' ', '\t', '-', '#']) {
        return None;
    }
    let (key, _) = line.split_once(':')?;
    let key = key.trim();
    (!key.is_empty()).then_some(key)
}

/// Groups frontmatter lines into (key, lines) entries. Lines before the first
/// key get an empty key so they are kept.
fn frontmatter_entries<'a>(lines: &[&'a str]) -> Vec<(String, Vec<&'a str>)> {
    let mut entries: Vec<(String, Vec<&'a str>)> = Vec::new();
    for line in lines {
        match top_level_key(line) {
            Some(key) => entries.push((key.to_string(), vec![line])),
            None => match entries.last_mut() {
                Some((_, ls)) => ls.push(line),
                None => entries.push((String::new(), vec![line])),
            },
        }
    }
    entries
}

fn unquote(value: &str) -> &str {
    let v = value.trim();
    v.strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .or_else(|| v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')))
        .unwrap_or(v)
}

/// The `feedlight_id` recorded in a note's frontmatter, if any.
fn note_id(text: &str) -> Option<String> {
    let (fm, _) = split_frontmatter(text);
    fm?.iter().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        (key.trim() == ID_KEY).then(|| unquote(value).to_string())
    })
}

/// Merges Feedlight's frontmatter and body into `existing` (or builds a new
/// note when `existing` is `None`).
fn merge_note(
    existing: Option<&str>,
    owned_keys: &[String],
    frontmatter: &str,
    body: &str,
) -> String {
    let managed = format!("{START_MARKER}\n{}\n{END_MARKER}", body.trim_end());

    let Some(existing) = existing else {
        return format!("---\n{}\n---\n{managed}\n\n", frontmatter.trim_end());
    };

    let (old_fm, rest) = split_frontmatter(existing);

    // Feedlight's keys first, then the user's own keys as they were.
    let mut fm_lines: Vec<&str> = frontmatter.trim_end().lines().collect();
    if let Some(old) = old_fm {
        for (key, lines) in frontmatter_entries(&old) {
            if !owned_keys.contains(&key) {
                fm_lines.extend(lines);
            }
        }
    }

    let new_rest = match (rest.find(START_MARKER), rest.find(END_MARKER)) {
        (Some(start), Some(end)) if end > start => format!(
            "{}{managed}{}",
            &rest[..start],
            &rest[end + END_MARKER.len()..]
        ),
        // Markers removed by the user: keep their text and add ours at the end.
        _ => {
            let user = rest.trim_end();
            if user.trim().is_empty() {
                format!("{managed}\n\n")
            } else {
                format!("{user}\n\n{managed}\n")
            }
        }
    };

    format!("---\n{}\n---\n{new_rest}", fm_lines.join("\n"))
}

/// Finds this item's note in `dir`: `Ok((path, Some(text)))` when it exists,
/// `Ok((path, None))` with the first free filename when it doesn't.
fn locate_note(
    dir: &Path,
    title: &str,
    item_id: &str,
) -> Result<(PathBuf, Option<String>), String> {
    let base = sanitize_filename(title);
    let mut free: Option<PathBuf> = None;
    for n in 1..=MAX_SUFFIX {
        let name = if n == 1 {
            format!("{base}.md")
        } else {
            format!("{base} ({n}).md")
        };
        let path = dir.join(name);
        if !path.exists() {
            // Keep looking: a later "(n)" file may still be this item's note
            // if an earlier one was deleted.
            free.get_or_insert(path);
            continue;
        }
        let text = fs::read_to_string(&path).map_err(|e| format!("Failed to read note: {e}"))?;
        if note_id(&text).as_deref() == Some(item_id) {
            return Ok((path, Some(text)));
        }
    }
    free.map(|p| (p, None))
        .ok_or_else(|| format!("Too many notes named \"{base}\""))
}

fn check_dir(dir: &str) -> Result<&Path, String> {
    let dir_path = Path::new(dir);
    if dir_path.is_dir() {
        Ok(dir_path)
    } else {
        Err(format!("Folder does not exist: {dir}"))
    }
}

/// Creates or updates the note for one article and returns its full path.
/// `owned_keys` are the frontmatter keys Feedlight writes (and may replace);
/// `frontmatter` is their YAML and `body` the managed markdown section.
#[tauri::command]
pub async fn sync_note(
    dir: String,
    item_id: String,
    title: String,
    owned_keys: Vec<String>,
    frontmatter: String,
    body: String,
) -> Result<String, String> {
    let dir_path = check_dir(&dir)?;
    let (path, existing) = locate_note(dir_path, &title, &item_id)?;
    let content = merge_note(existing.as_deref(), &owned_keys, &frontmatter, &body);
    if existing.as_deref() != Some(content.as_str()) {
        fs::write(&path, content).map_err(|e| format!("Failed to write note: {e}"))?;
    }
    Ok(path.display().to_string())
}

/// The full path of an article's existing note, or `None` if there is none.
#[tauri::command]
pub async fn find_note(
    dir: String,
    item_id: String,
    title: String,
) -> Result<Option<String>, String> {
    let dir_path = check_dir(&dir)?;
    let (path, existing) = locate_note(dir_path, &title, &item_id)?;
    Ok(existing.map(|_| path.display().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_ordinary_titles_untouched() {
        assert_eq!(sanitize_filename("A Good Title"), "A Good Title");
    }

    #[test]
    fn replaces_path_and_shell_metacharacters_with_spaces() {
        assert_eq!(
            sanitize_filename(r#"a/b\c:d*e?f"g<h>i|j"#),
            "a b c d e f g h i j"
        );
    }

    #[test]
    fn collapses_whitespace_and_trims() {
        assert_eq!(
            sanitize_filename("  many   spaces \n here "),
            "many spaces here"
        );
    }

    #[test]
    fn falls_back_to_untitled_when_nothing_survives() {
        assert_eq!(sanitize_filename("///"), "Untitled");
        assert_eq!(sanitize_filename(""), "Untitled");
    }

    #[test]
    fn truncates_to_120_characters() {
        let long = "x".repeat(400);
        assert_eq!(sanitize_filename(&long).chars().count(), 120);
    }

    #[test]
    fn keeps_non_ascii_titles() {
        assert_eq!(
            sanitize_filename("Übertragung — Artikel"),
            "Übertragung — Artikel"
        );
    }

    fn owned() -> Vec<String> {
        ["title", "tags", "feedlight_id"]
            .iter()
            .map(|s| s.to_string())
            .collect()
    }

    const FM_V1: &str = "title: \"Old\"\ntags:\n  - \"a\"\nfeedlight_id: \"item-1\"";
    const FM_V2: &str = "title: \"New\"\ntags: []\nfeedlight_id: \"item-1\"";

    #[test]
    fn builds_a_new_note() {
        let note = merge_note(None, &owned(), FM_V1, "# Old\n");
        assert_eq!(
            note,
            "---\ntitle: \"Old\"\ntags:\n  - \"a\"\nfeedlight_id: \"item-1\"\n---\n\
             <!-- feedlight:start -->\n# Old\n<!-- feedlight:end -->\n\n"
        );
        assert_eq!(note_id(&note).as_deref(), Some("item-1"));
    }

    #[test]
    fn updates_only_the_managed_section_and_keeps_user_text() {
        let mut note = merge_note(None, &owned(), FM_V1, "# Old");
        note.push_str("My own thoughts.\n");
        let updated = merge_note(Some(&note), &owned(), FM_V2, "# New");
        assert!(updated.contains("<!-- feedlight:start -->\n# New\n<!-- feedlight:end -->"));
        assert!(!updated.contains("# Old"));
        assert!(updated.ends_with("My own thoughts.\n"));
    }

    #[test]
    fn replaces_owned_keys_including_list_items_and_keeps_user_keys() {
        let note = "---\ntitle: \"Old\"\nrating: 5\ntags:\n  - \"a\"\n  - \"b\"\n\
                    aliases: [x]\nfeedlight_id: \"item-1\"\n---\n\
                    <!-- feedlight:start -->\nold\n<!-- feedlight:end -->\n";
        let updated = merge_note(Some(note), &owned(), FM_V2, "new");
        let (fm, _) = split_frontmatter(&updated);
        assert_eq!(
            fm.unwrap(),
            vec![
                "title: \"New\"",
                "tags: []",
                "feedlight_id: \"item-1\"",
                "rating: 5",
                "aliases: [x]"
            ]
        );
    }

    #[test]
    fn adds_the_section_at_the_end_when_markers_were_removed() {
        let note = "---\nfeedlight_id: \"item-1\"\n---\nUser rewrote everything.\n";
        let updated = merge_note(Some(note), &owned(), FM_V2, "new");
        assert!(updated.contains(
            "User rewrote everything.\n\n<!-- feedlight:start -->\nnew\n<!-- feedlight:end -->\n"
        ));
    }

    #[test]
    fn handles_a_note_without_frontmatter() {
        let updated = merge_note(Some("just text\n"), &owned(), FM_V2, "new");
        assert!(updated.starts_with("---\ntitle: \"New\"\n"));
        assert!(updated.contains("just text\n\n<!-- feedlight:start -->"));
    }

    #[test]
    fn reads_quoted_and_unquoted_ids() {
        assert_eq!(
            note_id("---\nfeedlight_id: abc\n---\n").as_deref(),
            Some("abc")
        );
        assert_eq!(
            note_id("---\nfeedlight_id: 'abc'\n---\n").as_deref(),
            Some("abc")
        );
        assert_eq!(note_id("no frontmatter"), None);
        assert_eq!(note_id("---\nfeedlight_id: abc\nnever closed"), None);
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("feedlight-export-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sync(dir: &Path, id: &str, title: &str, body: &str) -> String {
        let fm = format!("title: \"{title}\"\nfeedlight_id: \"{id}\"");
        tauri::async_runtime::block_on(sync_note(
            dir.display().to_string(),
            id.to_string(),
            title.to_string(),
            owned(),
            fm,
            body.to_string(),
        ))
        .unwrap()
    }

    #[test]
    fn same_title_different_articles_get_separate_notes() {
        let dir = temp_dir("collide");
        let a = sync(&dir, "a", "Same", "A");
        let b = sync(&dir, "b", "Same", "B");
        assert!(a.ends_with("Same.md"));
        assert!(b.ends_with("Same (2).md"));
        // Updating each finds its own file again.
        assert_eq!(sync(&dir, "b", "Same", "B2"), b);
        assert!(fs::read_to_string(&b).unwrap().contains("B2"));
        assert!(fs::read_to_string(&a).unwrap().contains("\nA\n"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn never_overwrites_a_users_file_with_the_same_name() {
        let dir = temp_dir("userfile");
        fs::write(dir.join("Title.md"), "my own note").unwrap();
        let path = sync(&dir, "x", "Title", "body");
        assert!(path.ends_with("Title (2).md"));
        assert_eq!(
            fs::read_to_string(dir.join("Title.md")).unwrap(),
            "my own note"
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn find_note_reports_only_existing_notes() {
        let dir = temp_dir("find");
        let find = |id: &str| {
            tauri::async_runtime::block_on(find_note(
                dir.display().to_string(),
                id.to_string(),
                "T".to_string(),
            ))
            .unwrap()
        };
        assert_eq!(find("x"), None);
        let path = sync(&dir, "x", "T", "body");
        assert_eq!(find("x"), Some(path));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_a_missing_folder() {
        let err = tauri::async_runtime::block_on(sync_note(
            "/definitely/not/here".into(),
            "x".into(),
            "T".into(),
            owned(),
            String::new(),
            String::new(),
        ))
        .unwrap_err();
        assert!(err.contains("Folder does not exist"));
    }
}
