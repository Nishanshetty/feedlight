use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use super::provider::{AiConfig, ChatMessage};
use crate::commands::credentials::read_secret;

const API_BASE: &str = "https://generativelanguage.googleapis.com/v1beta";

/// Reads the user's Gemini API key from the system keychain. Stored there by
/// `set_credential`, so it never travels over IPC with a request.
fn api_key() -> Result<String, String> {
    read_secret("gemini_api_key")
}

fn client(timeout_secs: u64) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(timeout_secs))
        .build()
        .map_err(|e| e.to_string())
}

// ── Wire types ───────────────────────────────────────────────────────────────

#[derive(Serialize)]
struct Part {
    text: String,
}

#[derive(Serialize)]
struct Content {
    role: &'static str,
    parts: Vec<Part>,
}

#[derive(Serialize)]
struct SystemInstruction {
    parts: Vec<Part>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerateRequest {
    contents: Vec<Content>,
    #[serde(skip_serializing_if = "Option::is_none")]
    system_instruction: Option<SystemInstruction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generation_config: Option<GenerationConfig>,
}

/// Structured output: with a MIME type and schema set, Gemini answers with JSON
/// that matches the schema instead of prose around it.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenerationConfig {
    response_mime_type: &'static str,
    response_schema: serde_json::Value,
}

#[derive(Deserialize)]
struct RespPart {
    #[serde(default)]
    text: Option<String>,
}

#[derive(Deserialize)]
struct RespContent {
    #[serde(default)]
    parts: Vec<RespPart>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Candidate {
    #[serde(default)]
    content: Option<RespContent>,
    #[serde(default)]
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PromptFeedback {
    #[serde(default)]
    block_reason: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GenerateResponse {
    #[serde(default)]
    candidates: Vec<Candidate>,
    #[serde(default)]
    prompt_feedback: Option<PromptFeedback>,
}

#[derive(Deserialize)]
struct ApiError {
    message: String,
}

#[derive(Deserialize)]
struct ApiErrorEnvelope {
    error: ApiError,
}

// ── Helpers ──────────────────────────────────────────────────────────────────

/// Turns a failed response into the most useful message we can get. Gemini puts
/// the real reason (bad key, unknown model, quota) in a JSON error envelope, so
/// prefer that over the bare status code.
async fn http_error(resp: reqwest::Response) -> String {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    match serde_json::from_str::<ApiErrorEnvelope>(&body) {
        Ok(env) => format!("Gemini: {}", env.error.message),
        Err(_) => format!("Gemini returned HTTP {status}"),
    }
}

/// Concatenates the text parts of the first candidate, if any.
fn candidate_text(resp: &GenerateResponse) -> String {
    resp.candidates
        .first()
        .and_then(|c| c.content.as_ref())
        .map(|c| {
            c.parts
                .iter()
                .filter_map(|p| p.text.as_deref())
                .collect::<String>()
        })
        .unwrap_or_default()
}

/// A finish reason that means the output is unusable, as opposed to `STOP` (done)
/// or `MAX_TOKENS` (truncated but still worth showing).
fn fatal_finish_reason(reason: &str) -> bool {
    !matches!(reason, "STOP" | "MAX_TOKENS" | "FINISH_REASON_UNSPECIFIED")
}

/// Gemini can answer HTTP 200 and then refuse — a blocked prompt or a non-STOP
/// finish reason with no text. Turn that into a real error instead of letting
/// the caller show an empty summary.
fn check_refusal(resp: &GenerateResponse, text: &str) -> Result<(), String> {
    if let Some(reason) = resp
        .prompt_feedback
        .as_ref()
        .and_then(|f| f.block_reason.as_deref())
    {
        return Err(format!("Gemini blocked this request ({reason})"));
    }
    if text.is_empty() {
        if let Some(reason) = resp
            .candidates
            .first()
            .and_then(|c| c.finish_reason.as_deref())
        {
            if fatal_finish_reason(reason) {
                return Err(format!("Gemini returned no output ({reason})"));
            }
        }
    }
    Ok(())
}

fn build_body(system: Option<String>, contents: Vec<Content>) -> GenerateRequest {
    GenerateRequest {
        contents,
        system_instruction: system.map(|text| SystemInstruction {
            parts: vec![Part { text }],
        }),
        generation_config: None,
    }
}

fn user_turn(text: String) -> Content {
    Content {
        role: "user",
        parts: vec![Part { text }],
    }
}

/// Reads an SSE stream, handing each `data:` payload to `on_event`. Buffers
/// across chunk boundaries the same way the Ollama NDJSON reader does.
async fn read_sse_events<F: FnMut(&str)>(
    resp: &mut reqwest::Response,
    mut on_event: F,
) -> Result<(), String> {
    let mut buf: Vec<u8> = Vec::new();
    let mut handle = |line: &str| {
        let line = line.trim();
        if let Some(payload) = line.strip_prefix("data:") {
            let payload = payload.trim();
            if !payload.is_empty() && payload != "[DONE]" {
                on_event(payload);
            }
        }
    };

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Stream error: {e}"))?
    {
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            handle(&String::from_utf8_lossy(&line_bytes));
        }
    }
    if !buf.is_empty() {
        handle(&String::from_utf8_lossy(&buf));
    }
    Ok(())
}

/// Shared streaming path: POST to `:streamGenerateContent?alt=sse` and forward
/// every text delta to `on_token`.
async fn stream_request(
    cfg: &AiConfig,
    body: GenerateRequest,
    timeout_secs: u64,
    on_token: &Channel<String>,
) -> Result<String, String> {
    let key = api_key()?;
    let url = format!("{API_BASE}/models/{}:streamGenerateContent", cfg.model);

    let mut resp = client(timeout_secs)?
        .post(&url)
        .query(&[("key", key.as_str()), ("alt", "sse")])
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Gemini: {e}"))?;

    if !resp.status().is_success() {
        return Err(http_error(resp).await);
    }

    let mut full = String::new();
    let mut refusal: Option<String> = None;
    read_sse_events(&mut resp, |payload| {
        let Ok(event) = serde_json::from_str::<GenerateResponse>(payload) else {
            return;
        };
        let text = candidate_text(&event);
        if !text.is_empty() {
            full.push_str(&text);
            let _ = on_token.send(text);
        } else if refusal.is_none() {
            if let Err(e) = check_refusal(&event, "") {
                refusal = Some(e);
            }
        }
    })
    .await?;

    // Only surface a mid-stream refusal if nothing usable came through.
    if full.trim().is_empty() {
        if let Some(e) = refusal {
            return Err(e);
        }
    }

    Ok(full.trim().to_string())
}

// ── Model list ───────────────────────────────────────────────────────────────

/// One model the key can use, for the Settings picker. `name` is the id the
/// API takes (`gemini-2.5-pro`), without the `models/` prefix it is listed with.
#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct GeminiModel {
    pub name: String,
    pub display_name: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListedModel {
    name: String,
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    supported_generation_methods: Vec<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ListModelsResponse {
    #[serde(default)]
    models: Vec<ListedModel>,
    #[serde(default)]
    next_page_token: Option<String>,
}

/// Lists the models the saved key can use. Google pages the list, so this
/// follows `nextPageToken`, with a cap in case a page token never runs out.
pub async fn list_models() -> Result<Vec<GeminiModel>, String> {
    let key = api_key()?;
    let url = format!("{API_BASE}/models");
    let mut listed = Vec::new();
    let mut page_token: Option<String> = None;

    for _ in 0..10 {
        let mut req = client(15)?
            .get(&url)
            .query(&[("key", key.as_str()), ("pageSize", "1000")]);
        if let Some(token) = &page_token {
            req = req.query(&[("pageToken", token.as_str())]);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Failed to reach Gemini: {e}"))?;
        if !resp.status().is_success() {
            return Err(http_error(resp).await);
        }
        let page: ListModelsResponse = resp
            .json()
            .await
            .map_err(|e| format!("Invalid response: {e}"))?;
        listed.extend(page.models);
        page_token = page.next_page_token.filter(|t| !t.is_empty());
        if page_token.is_none() {
            break;
        }
    }

    Ok(text_models(listed))
}

/// Keeps the models summaries and chat can use: Gemini and Gemma models that
/// support `generateContent` and answer in text. Everything else Google lists
/// (Lyria, Imagen, Veo, agents) is left out, so a new kind of model stays out
/// until it is added here. The field is free text, so a hidden model can still
/// be typed.
///
/// Within the two families, speech, image ("Nano Banana") and embedding
/// variants are dropped too. Some of those support `generateContent`, but they
/// do not return text, so their names are the only reliable sign.
fn text_models(listed: Vec<ListedModel>) -> Vec<GeminiModel> {
    const FAMILIES: [&str; 2] = ["gemini-", "gemma-"];
    const NOT_TEXT: [&str; 4] = ["tts", "image", "embedding", "audio"];
    let mut models: Vec<GeminiModel> = listed
        .into_iter()
        .filter(|m| {
            m.supported_generation_methods
                .iter()
                .any(|g| g == "generateContent")
        })
        .map(|m| GeminiModel {
            name: m
                .name
                .strip_prefix("models/")
                .unwrap_or(&m.name)
                .to_string(),
            display_name: m.display_name.filter(|d| !d.trim().is_empty()),
        })
        .filter(|m| {
            let lower = m.name.to_lowercase();
            FAMILIES.iter().any(|f| lower.starts_with(f))
                && !NOT_TEXT.iter().any(|word| lower.contains(word))
        })
        .collect();
    models.sort_by(|a, b| sort_key(&a.name).cmp(&sort_key(&b.name)));
    models.dedup_by(|a, b| a.name == b.name);
    models
}

/// Picker order: Gemini models first, newest version first (3.6 before 2.5),
/// then Gemma alphabetically. Names that
/// tie on version sort alphabetically, which also puts duplicates side by side
/// for `dedup_by`.
fn sort_key(name: &str) -> (bool, std::cmp::Reverse<Option<Vec<u32>>>, &str) {
    let version = name.strip_prefix("gemini-").map(|rest| {
        rest.split('-')
            .next()
            .unwrap_or("")
            .split('.')
            .map_while(|part| part.parse::<u32>().ok())
            .collect::<Vec<u32>>()
    });
    let is_gemini = version.is_some();
    let version = version.filter(|v| !v.is_empty());
    (!is_gemini, std::cmp::Reverse(version), name)
}

// ── Provider surface ─────────────────────────────────────────────────────────

async fn generate(
    cfg: &AiConfig,
    body: GenerateRequest,
    timeout_secs: u64,
) -> Result<String, String> {
    let key = api_key()?;
    let url = format!("{API_BASE}/models/{}:generateContent", cfg.model);

    let resp = client(timeout_secs)?
        .post(&url)
        .query(&[("key", key.as_str())])
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Gemini: {e}"))?;

    if !resp.status().is_success() {
        return Err(http_error(resp).await);
    }

    let parsed: GenerateResponse = resp
        .json()
        .await
        .map_err(|e| format!("Invalid response: {e}"))?;

    let text = candidate_text(&parsed);
    check_refusal(&parsed, &text)?;

    Ok(text.trim().to_string())
}

pub async fn complete(cfg: &AiConfig, prompt: String, timeout_secs: u64) -> Result<String, String> {
    generate(cfg, build_body(None, vec![user_turn(prompt)]), timeout_secs).await
}

/// Like `complete`, with the answer constrained to a JSON string array.
pub async fn complete_json_list(
    cfg: &AiConfig,
    prompt: String,
    max_items: usize,
    timeout_secs: u64,
) -> Result<String, String> {
    generate(cfg, json_list_body(prompt, max_items), timeout_secs).await
}

fn json_list_body(prompt: String, max_items: usize) -> GenerateRequest {
    let mut body = build_body(None, vec![user_turn(prompt)]);
    body.generation_config = Some(GenerationConfig {
        response_mime_type: "application/json",
        response_schema: serde_json::json!({
            "type": "ARRAY",
            "items": { "type": "STRING" },
            "maxItems": max_items,
        }),
    });
    body
}

pub async fn chat_stream(
    cfg: &AiConfig,
    system: String,
    history: Vec<ChatMessage>,
    question: String,
    timeout_secs: u64,
    on_token: &Channel<String>,
) -> Result<String, String> {
    // Gemini calls the assistant side "model" and takes the system prompt out of
    // band, in `systemInstruction`.
    let mut contents: Vec<Content> = history
        .into_iter()
        .map(|m| Content {
            role: if m.role == "assistant" || m.role == "model" {
                "model"
            } else {
                "user"
            },
            parts: vec![Part { text: m.content }],
        })
        .collect();
    contents.push(user_turn(question));

    let body = build_body(Some(system), contents);
    stream_request(cfg, body, timeout_secs, on_token).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed(name: &str, display: Option<&str>, methods: &[&str]) -> ListedModel {
        ListedModel {
            name: name.to_string(),
            display_name: display.map(str::to_string),
            supported_generation_methods: methods.iter().map(|m| m.to_string()).collect(),
        }
    }

    #[test]
    fn text_models_keeps_gemini_and_gemma_text_models_only() {
        let models = text_models(vec![
            listed(
                "models/gemini-2.5-pro",
                Some("Gemini 2.5 Pro"),
                &["generateContent", "countTokens"],
            ),
            listed("models/text-embedding-004", None, &["embedContent"]),
            listed(
                "models/gemini-embedding-001",
                None,
                &["generateContent", "embedContent"],
            ),
            listed(
                "models/gemini-2.5-flash-preview-tts",
                None,
                &["generateContent"],
            ),
            listed("models/gemini-2.5-flash-image", None, &["generateContent"]),
            listed(
                "models/gemini-2.5-flash-native-audio",
                None,
                &["generateContent"],
            ),
            listed("models/aqa", None, &["generateAnswer"]),
            listed("models/lyria-3-preview", None, &["generateContent"]),
            listed(
                "models/antigravity-preview-latest",
                Some("Antigravity Agent Preview"),
                &["generateContent"],
            ),
            listed("models/imagen-4.0-generate-001", None, &["predict"]),
            listed("models/gemini-2.0-flash", Some("  "), &["generateContent"]),
        ]);
        assert_eq!(
            models,
            vec![
                GeminiModel {
                    name: "gemini-2.5-pro".to_string(),
                    display_name: Some("Gemini 2.5 Pro".to_string()),
                },
                GeminiModel {
                    name: "gemini-2.0-flash".to_string(),
                    display_name: None,
                },
            ]
        );
    }

    #[test]
    fn text_models_sorts_and_drops_duplicates() {
        let models = text_models(vec![
            listed("models/gemini-b", None, &["generateContent"]),
            listed("models/gemini-a", None, &["generateContent"]),
            listed("models/gemini-b", None, &["generateContent"]),
        ]);
        let names: Vec<&str> = models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["gemini-a", "gemini-b"]);
    }

    #[test]
    fn text_models_lists_newest_gemini_first_then_gemma() {
        let models = text_models(vec![
            listed("models/gemini-2.5-pro", None, &["generateContent"]),
            listed("models/gemma-3-27b-it", None, &["generateContent"]),
            listed("models/gemini-exp-1206", None, &["generateContent"]),
            listed("models/gemini-3.6-flash", None, &["generateContent"]),
            listed("models/gemini-2.5-flash", None, &["generateContent"]),
            listed("models/gemini-3.5-flash-lite", None, &["generateContent"]),
        ]);
        let names: Vec<&str> = models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "gemini-3.6-flash",
                "gemini-3.5-flash-lite",
                "gemini-2.5-flash",
                "gemini-2.5-pro",
                "gemini-exp-1206",
                "gemma-3-27b-it",
            ]
        );
    }

    #[test]
    fn list_response_parses_without_optional_fields() {
        let page: ListModelsResponse =
            serde_json::from_str(r#"{"models":[{"name":"models/gemini-x"}]}"#).unwrap();
        assert_eq!(page.models.len(), 1);
        assert!(page.next_page_token.is_none());
        assert!(page.models[0].supported_generation_methods.is_empty());
    }

    #[test]
    fn json_list_body_asks_for_a_string_array() {
        let json = serde_json::to_value(json_list_body("p".to_string(), 7)).unwrap();
        let config = &json["generationConfig"];
        assert_eq!(config["responseMimeType"], "application/json");
        assert_eq!(config["responseSchema"]["type"], "ARRAY");
        assert_eq!(config["responseSchema"]["items"]["type"], "STRING");
        assert_eq!(config["responseSchema"]["maxItems"], 7);
        assert_eq!(json["contents"][0]["parts"][0]["text"], "p");
    }

    #[test]
    fn plain_bodies_send_no_generation_config() {
        let json =
            serde_json::to_value(build_body(None, vec![user_turn("p".to_string())])).unwrap();
        assert!(json.get("generationConfig").is_none());
        assert!(json.get("systemInstruction").is_none());
    }
}
