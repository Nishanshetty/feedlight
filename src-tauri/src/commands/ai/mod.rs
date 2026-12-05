//! AI features, split into *what to ask* (this file) and *who to ask*
//! (`provider` + one module per backend). Prompts live here and here only, so
//! adding a provider means implementing the functions in `provider.rs` — not
//! restating every prompt.

mod gemini;
mod ollama;
mod openai;
mod provider;

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

pub use provider::{AiConfig, ChatMessage, LocalModel, LocalProtocol};

#[derive(Deserialize)]
pub struct DigestArticle {
    pub title: String,
    pub content: String,
    pub feed_title: String,
}

/// One pick in the weekly newsletter, as the intro prompt sees it: the
/// article and the user's own public one-liner about it.
#[derive(Deserialize)]
pub struct NewsletterArticle {
    pub title: String,
    pub source: String,
    #[serde(default)]
    pub comment: String,
    #[serde(default)]
    pub quote: Option<String>,
}

/// Most picks and characters per field the intro prompt includes.
const NEWSLETTER_MAX_ARTICLES: usize = 15;
const NEWSLETTER_MAX_SNIPPET_CHARS: usize = 200;

#[derive(Serialize)]
pub struct DigestResult {
    pub overall_summary: String,
    pub article_count: usize,
}

/// Lists the models the Local provider offers, over whichever protocol it is
/// configured for. Powers both the Settings model picker and the "Test" button;
/// `base_url` comes straight from the field the user is editing, so an unsaved
/// URL is still checked as typed.
#[tauri::command]
pub async fn list_local_models(
    base_url: String,
    protocol: LocalProtocol,
) -> Result<Vec<LocalModel>, String> {
    match protocol {
        LocalProtocol::Ollama => ollama::list_models(&base_url).await,
        LocalProtocol::OpenAi => openai::list_models(&base_url).await,
    }
}

/// Verifies the saved key and the chosen model with a minimal generation.
///
/// Deliberately a real `generateContent` call rather than a model listing: it
/// proves key, model and API-enablement in one shot, and when the Gemini API is
/// disabled on the key's project this endpoint names the project and links the
/// activation page — where `ListModels` only says "requests are blocked".
#[tauri::command]
pub async fn check_gemini(config: AiConfig) -> Result<(), String> {
    provider::complete(&config, "Reply with the single word: OK".to_string(), 30).await?;
    Ok(())
}

#[tauri::command]
pub async fn chat_article(
    config: AiConfig,
    article_text: String,
    history: Vec<ChatMessage>,
    question: String,
    on_token: Channel<String>,
) -> Result<String, String> {
    let truncated: String = article_text.chars().take(6000).collect();

    let system = format!(
        "You are a helpful assistant. Answer questions about the following article. \
Be concise and accurate. If the answer isn't in the article, say so.\n\n---\n{truncated}"
    );

    provider::chat_stream(&config, system, history, question, 120, &on_token).await
}

#[tauri::command]
pub async fn suggest_questions(
    config: AiConfig,
    article_text: String,
    history: Vec<ChatMessage>,
) -> Result<Vec<String>, String> {
    let truncated: String = article_text.chars().take(3000).collect();

    let context = if history.is_empty() {
        format!("Article:\n{truncated}")
    } else {
        let convo: String = history
            .iter()
            .map(|m| format!("{}: {}", m.role, m.content))
            .collect::<Vec<_>>()
            .join("\n");
        format!("Article:\n{truncated}\n\nConversation so far:\n{convo}")
    };

    let prompt = format!(
        "{context}\n\n\
Suggest exactly 3 short, distinct questions a reader might want to ask next. \
Return ONLY a JSON array of 3 strings, no explanation, no markdown. \
Example: [\"What caused X?\", \"How does Y work?\", \"What is the impact of Z?\"]"
    );

    let raw = provider::complete(&config, prompt, 60).await?;
    let questions = provider::parse_json_array(&raw, "suggestions")?;

    Ok(questions.into_iter().take(3).collect())
}

/// Most key points an article gets. A short article needs two or three; past
/// seven a list stops being a summary and becomes the article in fragments.
const MAX_KEY_POINTS: usize = 7;

/// Tokens kept free for the instructions and the answer when sizing the
/// article to the model's context window.
const PROMPT_RESERVE_TOKENS: u32 = 1024;

/// Characters per token assumed when sizing text. English averages about four;
/// three leaves room for languages that tokenize less efficiently.
const CHARS_PER_TOKEN: usize = 3;

/// How many characters of article fit in a context of `context_tokens`.
fn article_budget_chars(context_tokens: u32) -> usize {
    let usable = context_tokens
        .saturating_sub(PROMPT_RESERVE_TOKENS)
        .max(1024);
    usable as usize * CHARS_PER_TOKEN
}

/// The article as the model gets it: whole when it fits, otherwise its opening
/// three quarters and closing quarter of the budget, so the conclusion is never
/// the part that's lost.
fn fit_text(text: &str, max_chars: usize) -> String {
    let total = text.chars().count();
    if total <= max_chars {
        return text.to_string();
    }
    let head_len = max_chars * 3 / 4;
    let tail_len = max_chars - head_len;
    let head: String = text.chars().take(head_len).collect();
    let tail: String = text.chars().skip(total - tail_len).collect();
    format!("{head}\n\n[…]\n\n{tail}")
}

/// One key point as plain text. Models add list markers and Markdown emphasis
/// even when told not to, and the card shows text as is.
fn clean_point(raw: &str) -> String {
    let mut t = raw
        .trim()
        .trim_start_matches(['-', '\u{2022}', '\u{2013}', '*', ' '])
        .trim_start();
    // "1. " or "1) " numbering, but not a sentence that starts with a number.
    let digits = t.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 {
        let rest = &t[digits..];
        if let Some(after) = rest.strip_prefix(". ").or_else(|| rest.strip_prefix(") ")) {
            t = after.trim_start();
        }
    }
    let t = t
        .replace("**", "")
        .replace("__", "")
        .replace(['*', '`'], "");
    // A lone `_` that opens or closes a word is emphasis; one inside a word
    // (snake_case) is kept.
    let chars: Vec<char> = t.chars().collect();
    let mut out = String::with_capacity(t.len());
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' {
            let before = i.checked_sub(1).map(|j| chars[j]);
            let after = chars.get(i + 1).copied();
            let inside = before.is_some_and(char::is_alphanumeric)
                && after.is_some_and(char::is_alphanumeric);
            if !inside {
                continue;
            }
        }
        out.push(c);
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn key_points_prompt(title: Option<&str>, article: &str) -> String {
    let title_line = title
        .map(str::trim)
        .filter(|t| !t.is_empty())
        .map(|t| format!("Title: {t}\n\n"))
        .unwrap_or_default();
    // Instructions come after the article: if a server still cuts the prompt
    // to fit its context, it drops the start, and the task survives.
    format!(
        "{title_line}Article:\n{article}\n\n---\n\
List the key points of the article above. Use as many as the article needs, \
from 2 to {MAX_KEY_POINTS}: a short article may need only 2 or 3. Never pad the list or repeat a point. \
Each key point is one crisp, factual sentence in plain text, with no Markdown. \
Write in the same language as the article. \
Return ONLY a JSON array of strings, with no explanation before or after it."
    )
}

/// Key points for the reader's card. The article goes in whole when the
/// model's context allows; see `fit_text` for when it doesn't.
#[tauri::command]
pub async fn key_takeaways(
    config: AiConfig,
    title: Option<String>,
    text: String,
) -> Result<Vec<String>, String> {
    let context = provider::context_tokens(&config).await;
    let article = fit_text(&text, article_budget_chars(context));
    let prompt = key_points_prompt(title.as_deref(), &article);

    let raw = provider::complete_json_list(&config, prompt, MAX_KEY_POINTS, 180).await?;
    let points = provider::parse_json_array(&raw, "key points")?;

    Ok(points
        .iter()
        .map(|p| clean_point(p))
        .filter(|p| !p.is_empty())
        .take(MAX_KEY_POINTS)
        .collect())
}

/// A 2–3 sentence intro for the weekly newsletter, in the user's voice, built
/// from their picks and their own one-liners about them.
#[tauri::command]
pub async fn newsletter_intro(
    config: AiConfig,
    articles: Vec<NewsletterArticle>,
) -> Result<String, String> {
    if articles.is_empty() {
        return Ok(String::new());
    }
    let raw = provider::complete(&config, newsletter_intro_prompt(&articles), 120).await?;
    Ok(clean_intro(&raw))
}

fn newsletter_intro_prompt(articles: &[NewsletterArticle]) -> String {
    let clip = |s: &str| -> String {
        let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
        s.chars().take(NEWSLETTER_MAX_SNIPPET_CHARS).collect()
    };
    let mut list = String::new();
    for (i, a) in articles.iter().take(NEWSLETTER_MAX_ARTICLES).enumerate() {
        list.push_str(&format!(
            "{}. \"{}\" ({})\n",
            i + 1,
            clip(&a.title),
            clip(&a.source)
        ));
        if !a.comment.trim().is_empty() {
            list.push_str(&format!("   Why I picked it: {}\n", clip(&a.comment)));
        }
        if let Some(q) = a.quote.as_deref().filter(|q| !q.trim().is_empty()) {
            list.push_str(&format!("   Quote: \"{}\"\n", clip(q)));
        }
    }
    // Instructions after the list, so a server that trims the prompt from the
    // start keeps the task.
    format!(
        "These are the articles I picked for this week's issue, with what I said \
about each:\n\n{list}\n---\n\
Write the opening paragraph of my weekly reading newsletter for friends and colleagues. \
2 or 3 sentences, first person, warm and plain. Build on what I said about the \
articles; name the common threads or the one or two pieces that stood out; don't \
list every article and don't invent opinions I didn't give. \
Plain text only: no title, no greeting, no Markdown, no quotation marks around the paragraph. \
Write in the same language as the articles."
    )
}

/// The model's paragraph without surrounding quotes or a leading label.
fn clean_intro(raw: &str) -> String {
    let mut text = raw.trim();
    for label in ["Intro:", "Introduction:", "Opening:"] {
        if let Some(rest) = text.strip_prefix(label) {
            text = rest.trim_start();
        }
    }
    let text = text.trim_matches(|c| matches!(c, '"' | '“' | '”')).trim();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[tauri::command]
pub async fn generate_digest(
    config: AiConfig,
    articles: Vec<DigestArticle>,
) -> Result<DigestResult, String> {
    let article_count = articles.len();
    if article_count == 0 {
        return Ok(DigestResult {
            overall_summary: String::new(),
            article_count: 0,
        });
    }

    // Group articles by feed and build a compact prompt (300 chars per article)
    let mut by_feed: std::collections::BTreeMap<&str, Vec<&DigestArticle>> =
        std::collections::BTreeMap::new();
    for a in articles.iter().take(40) {
        by_feed.entry(a.feed_title.as_str()).or_default().push(a);
    }

    let mut sections = String::new();
    for (feed, items) in &by_feed {
        sections.push_str(&format!("\n== {feed} ==\n"));
        for (i, a) in items.iter().enumerate() {
            let snippet: String = a.content.chars().take(300).collect();
            sections.push_str(&format!("{}. \"{}\"\n{snippet}\n\n", i + 1, a.title));
        }
    }

    let prompt = format!(
        "The following are news articles published in the last 24 hours, grouped by source.\n\
Write exactly 4-6 key highlights covering the main themes and notable stories. \
Each highlight must be one crisp sentence. \
Output ONLY a plain list — one highlight per line, each line starting with \"- \". \
No intro, no outro, no blank lines between items, no markdown other than the leading dash.\n\
{sections}"
    );

    let overall_summary = provider::complete(&config, prompt, 180).await?;

    Ok(DigestResult {
        overall_summary,
        article_count,
    })
}

#[tauri::command]
pub async fn generate_discover_queries(
    config: AiConfig,
    feed_titles: Vec<String>,
) -> Result<Vec<String>, String> {
    if feed_titles.is_empty() {
        return Ok(vec![]);
    }

    let titles = feed_titles
        .iter()
        .take(20)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    let prompt = format!(
        "Based on these RSS feed subscriptions: {titles}\n\
         Generate exactly 4 web search queries to discover new relevant articles the user would enjoy.\n\
         Return ONLY a valid JSON array of strings, nothing else.\n\
         Example: [\"query 1\", \"query 2\", \"query 3\", \"query 4\"]"
    );

    let raw = provider::complete(&config, prompt, 60).await?;
    let queries = provider::parse_json_array(&raw, "queries")?;

    Ok(queries
        .into_iter()
        .filter(|q| !q.trim().is_empty())
        .take(5)
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn article(title: &str) -> NewsletterArticle {
        NewsletterArticle {
            title: title.into(),
            source: "Alpha Blog".into(),
            comment: "The clearest take on indexes".into(),
            quote: Some("Use B-tree by default.".into()),
        }
    }

    #[test]
    fn newsletter_prompt_lists_picks_with_comments_and_quotes() {
        let p = newsletter_intro_prompt(&[article("Postgres indexing tips")]);
        // The task comes after the list.
        assert!(p.find("Postgres").unwrap() < p.find("opening paragraph").unwrap());
        assert!(p.contains("1. \"Postgres indexing tips\" (Alpha Blog)"));
        assert!(p.contains("Why I picked it: The clearest take on indexes"));
        assert!(p.contains("Quote: \"Use B-tree by default.\""));

        let bare = NewsletterArticle {
            title: "t".into(),
            source: "s".into(),
            comment: "  ".into(),
            quote: Some(" ".into()),
        };
        let p = newsletter_intro_prompt(&[bare]);
        assert!(!p.contains("Why I picked it"), "blank comments are skipped");
        assert!(!p.contains("Quote:"), "blank quotes are skipped");
    }

    #[test]
    fn newsletter_prompt_is_bounded() {
        let many: Vec<_> = (0..40).map(|i| article(&format!("Article {i}"))).collect();
        let p = newsletter_intro_prompt(&many);
        assert!(p.contains("15. "));
        assert!(!p.contains("16. "));

        let long = NewsletterArticle {
            title: "t".into(),
            source: "s".into(),
            comment: "x".repeat(1000),
            quote: None,
        };
        let p = newsletter_intro_prompt(&[long]);
        assert!(p.contains(&"x".repeat(NEWSLETTER_MAX_SNIPPET_CHARS)));
        assert!(!p.contains(&"x".repeat(NEWSLETTER_MAX_SNIPPET_CHARS + 1)));
    }

    #[test]
    fn intro_is_cleaned_up() {
        assert_eq!(
            clean_intro("  Intro: \"This week I kept\n coming back to databases.\"  "),
            "This week I kept coming back to databases."
        );
        assert_eq!(clean_intro("“Plain.”"), "Plain.");
    }

    #[test]
    fn a_text_that_fits_is_sent_whole() {
        let text = "a".repeat(100);
        assert_eq!(fit_text(&text, 100), text);
    }

    #[test]
    fn a_long_text_keeps_its_beginning_and_its_end() {
        let text = format!("{}{}{}", "B".repeat(600), "m".repeat(1000), "E".repeat(400));
        let fitted = fit_text(&text, 400);
        assert!(fitted.starts_with(&"B".repeat(300)));
        assert!(fitted.ends_with(&"E".repeat(100)));
        assert!(fitted.contains("[…]"));
        assert!(!fitted.contains('m'));
    }

    #[test]
    fn fitting_counts_characters_not_bytes() {
        let text = "é".repeat(10);
        assert_eq!(fit_text(&text, 10), text);
        assert_eq!(fit_text(&text, 8).chars().filter(|&c| c == 'é').count(), 8);
    }

    #[test]
    fn the_budget_leaves_room_for_the_prompt() {
        assert_eq!(article_budget_chars(16384), (16384 - 1024) * 3);
        assert_eq!(article_budget_chars(8192), (8192 - 1024) * 3);
        // A tiny or unknown window still leaves something to work with.
        assert_eq!(article_budget_chars(512), 1024 * 3);
    }

    #[test]
    fn clean_point_removes_markdown_emphasis_and_code_marks() {
        assert_eq!(
            clean_point("**Rates** rose by *half* a point in `Q3`."),
            "Rates rose by half a point in Q3."
        );
        assert_eq!(
            clean_point("_Very_ __important__ news."),
            "Very important news."
        );
    }

    #[test]
    fn clean_point_keeps_underscores_inside_words() {
        assert_eq!(
            clean_point("The snake_case name stays."),
            "The snake_case name stays."
        );
    }

    #[test]
    fn clean_point_strips_list_markers_but_not_leading_numbers() {
        assert_eq!(clean_point("- First point."), "First point.");
        assert_eq!(clean_point("\u{2022} Second point."), "Second point.");
        assert_eq!(clean_point("3. Third point."), "Third point.");
        assert_eq!(clean_point("2) Fourth point."), "Fourth point.");
        assert_eq!(
            clean_point("2026 was a record year."),
            "2026 was a record year."
        );
        assert_eq!(
            clean_point("3.5% growth expected."),
            "3.5% growth expected."
        );
    }

    #[test]
    fn clean_point_of_markup_only_is_empty() {
        assert_eq!(clean_point("  ** **  "), "");
    }

    #[test]
    fn the_prompt_puts_instructions_after_the_article_and_includes_the_title() {
        let prompt = key_points_prompt(Some("  Big News  "), "Body text.");
        assert!(prompt.starts_with("Title: Big News\n\nArticle:\nBody text."));
        let body = prompt.find("Body text.").unwrap();
        let task = prompt.find("List the key points").unwrap();
        assert!(task > body);
        assert!(prompt.contains("from 2 to 7"));
        assert!(prompt.contains("same language as the article"));
        assert!(prompt.contains("no Markdown"));
    }

    #[test]
    fn the_prompt_has_no_title_line_without_a_title() {
        assert!(key_points_prompt(None, "x").starts_with("Article:"));
        assert!(key_points_prompt(Some("   "), "x").starts_with("Article:"));
    }
}
