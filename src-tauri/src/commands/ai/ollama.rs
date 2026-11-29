//! Transport for Ollama's own API (`/api/tags`, `/api/chat`, `/api/generate`).
//! Selected by `protocol: "ollama"` on the Local provider.
//!
//! There is no bearer token here: Ollama's API has no notion of one, so this
//! module never reads the stored key and Settings shows no field for it. A token
//! left over from the OpenAI-compatible protocol is simply not sent.

use serde::{Deserialize, Serialize};
use tauri::ipc::Channel;

use super::provider::{
    context_tokens, http_client, status_error, AiConfig, ChatMessage, LocalModel, LocalProtocol,
};

const WHAT: &str = "Ollama";
const PROTOCOL: LocalProtocol = LocalProtocol::Ollama;

#[derive(Deserialize)]
struct TagsResponse {
    #[serde(default)]
    models: Vec<TagModel>,
}

#[derive(Deserialize)]
struct TagModel {
    name: String,
    #[serde(default)]
    size: Option<u64>,
    #[serde(default)]
    details: Option<ModelDetails>,
    #[serde(default)]
    modified_at: Option<String>,
}

#[derive(Deserialize)]
struct ModelDetails {
    #[serde(default)]
    parameter_size: Option<String>,
    #[serde(default)]
    quantization_level: Option<String>,
}

/// Request options. Only `num_ctx` is set: Ollama's default context is small
/// and, when a prompt doesn't fit, it silently drops the start of it.
#[derive(Serialize)]
struct Options {
    num_ctx: u32,
}

#[derive(Serialize)]
struct GenerateRequest<'a> {
    model: &'a str,
    prompt: String,
    stream: bool,
    /// A JSON schema the answer must match (structured outputs).
    #[serde(skip_serializing_if = "Option::is_none")]
    format: Option<serde_json::Value>,
    options: Options,
}

#[derive(Deserialize)]
struct GenerateResponse {
    response: String,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage>,
    stream: bool,
    options: Options,
}

/// The part of `/api/show` that carries the model's trained context window,
/// under an architecture-specific key such as `llama.context_length`.
#[derive(Deserialize)]
struct ShowResponse {
    #[serde(default)]
    model_info: Option<serde_json::Map<String, serde_json::Value>>,
}

#[derive(Deserialize)]
struct ChatResponseMessage {
    content: String,
}

#[derive(Deserialize)]
struct ChatStreamChunk {
    message: Option<ChatResponseMessage>,
}

/// Reads an NDJSON streaming response line by line, buffering across chunk
/// boundaries (a JSON line or UTF-8 sequence may be split between chunks).
async fn read_ndjson_lines<F: FnMut(&str)>(
    resp: &mut reqwest::Response,
    mut on_line: F,
) -> Result<(), String> {
    let mut buf: Vec<u8> = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Stream error: {e}"))?
    {
        buf.extend_from_slice(&chunk);
        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let line = line.trim();
            if !line.is_empty() {
                on_line(line);
            }
        }
    }
    if !buf.is_empty() {
        let line = String::from_utf8_lossy(&buf);
        let line = line.trim();
        if !line.is_empty() {
            on_line(line);
        }
    }
    Ok(())
}

/// Lists the models installed on an Ollama instance, newest name first.
pub async fn list_models(base_url: &str) -> Result<Vec<LocalModel>, String> {
    let url = format!("{}/api/tags", base_url.trim_end_matches('/'));
    let resp = http_client(5)?
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("Cannot reach Ollama: {e}"))?;

    let status = resp.status();
    if !status.is_success() {
        return Err(status_error(status, WHAT, &url, PROTOCOL));
    }

    let tags: TagsResponse = resp
        .json()
        .await
        .map_err(|e| format!("Invalid response: {e}"))?;

    Ok(map_tag_models(tags.models))
}

/// Turns Ollama's `/api/tags` entries into picker rows. Bytes become MB rounded
/// up, and the optional `details` block is flattened — older Ollama versions
/// omit it, which must not fail the whole listing.
fn map_tag_models(models: Vec<TagModel>) -> Vec<LocalModel> {
    let mut mapped: Vec<LocalModel> = models
        .into_iter()
        .map(|m| LocalModel {
            size_mb: m.size.map(|bytes| bytes.div_ceil(1_000_000)),
            parameter_size: m.details.as_ref().and_then(|d| d.parameter_size.clone()),
            quantization: m
                .details
                .as_ref()
                .and_then(|d| d.quantization_level.clone()),
            modified_at: m.modified_at,
            // `/api/tags` does not report a context window; that needs
            // `/api/show` per model, which the picker does not pay for.
            context_length: None,
            name: m.name,
        })
        .collect();
    mapped.sort_by(|a, b| a.name.cmp(&b.name));
    mapped
}

/// The model's trained context window, from `/api/show`. `Ok(None)` when Ollama
/// answers but doesn't say, which older versions do.
pub async fn model_context(cfg: &AiConfig) -> Result<Option<u32>, String> {
    let url = format!("{}/api/show", cfg.local_url());
    let resp = http_client(5)?
        .post(&url)
        .json(&serde_json::json!({ "model": cfg.model }))
        .send()
        .await
        .map_err(|e| format!("Failed to reach Ollama: {e}"))?;
    if !resp.status().is_success() {
        return Err(status_error(resp.status(), WHAT, &url, PROTOCOL));
    }
    let show: ShowResponse = resp
        .json()
        .await
        .map_err(|e| format!("Invalid response: {e}"))?;
    Ok(context_from_show(&show))
}

fn context_from_show(show: &ShowResponse) -> Option<u32> {
    show.model_info
        .as_ref()?
        .iter()
        .find(|(k, _)| k.ends_with(".context_length"))
        .and_then(|(_, v)| v.as_u64())
        .and_then(|n| u32::try_from(n).ok())
}

/// JSON schema for an array of at most `max_items` strings.
fn string_list_schema(max_items: usize) -> serde_json::Value {
    serde_json::json!({
        "type": "array",
        "items": { "type": "string" },
        "maxItems": max_items,
    })
}

async fn generate(
    cfg: &AiConfig,
    prompt: String,
    format: Option<serde_json::Value>,
    timeout_secs: u64,
) -> Result<String, (Option<reqwest::StatusCode>, String)> {
    let url = format!("{}/api/generate", cfg.local_url());
    let body = GenerateRequest {
        model: &cfg.model,
        prompt,
        stream: false,
        format,
        options: Options {
            num_ctx: context_tokens(cfg).await,
        },
    };

    let resp = http_client(timeout_secs)
        .map_err(|e| (None, e))?
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| (None, format!("Failed to reach Ollama: {e}")))?;

    let status = resp.status();
    if !status.is_success() {
        return Err((Some(status), status_error(status, WHAT, &url, PROTOCOL)));
    }

    let result: GenerateResponse = resp
        .json()
        .await
        .map_err(|e| (None, format!("Invalid response: {e}")))?;

    Ok(result.response.trim().to_string())
}

pub async fn complete(cfg: &AiConfig, prompt: String, timeout_secs: u64) -> Result<String, String> {
    generate(cfg, prompt, None, timeout_secs)
        .await
        .map_err(|(_, e)| e)
}

/// Like `complete`, with the answer constrained to a JSON string array. An
/// Ollama too old for schema `format` answers 400; it then gets one retry
/// without it, and the prompt alone has to do.
pub async fn complete_json_list(
    cfg: &AiConfig,
    prompt: String,
    max_items: usize,
    timeout_secs: u64,
) -> Result<String, String> {
    let schema = string_list_schema(max_items);
    match generate(cfg, prompt.clone(), Some(schema), timeout_secs).await {
        Ok(text) => Ok(text),
        Err((Some(reqwest::StatusCode::BAD_REQUEST), _)) => {
            complete(cfg, prompt, timeout_secs).await
        }
        Err((_, e)) => Err(e),
    }
}

pub async fn chat_stream(
    cfg: &AiConfig,
    system: String,
    history: Vec<ChatMessage>,
    question: String,
    timeout_secs: u64,
    on_token: &Channel<String>,
) -> Result<String, String> {
    let mut messages = vec![ChatMessage {
        role: "system".to_string(),
        content: system,
    }];
    messages.extend(history);
    messages.push(ChatMessage {
        role: "user".to_string(),
        content: question,
    });

    let url = format!("{}/api/chat", cfg.local_url());
    let body = ChatRequest {
        model: &cfg.model,
        messages,
        stream: true,
        options: Options {
            num_ctx: context_tokens(cfg).await,
        },
    };

    let mut resp = http_client(timeout_secs)?
        .post(&url)
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Failed to reach Ollama: {e}"))?;

    if !resp.status().is_success() {
        return Err(status_error(resp.status(), WHAT, &url, PROTOCOL));
    }

    let mut full = String::new();
    read_ndjson_lines(&mut resp, |line| {
        if let Ok(chunk) = serde_json::from_str::<ChatStreamChunk>(line) {
            if let Some(msg) = chunk.message {
                if !msg.content.is_empty() {
                    full.push_str(&msg.content);
                    let _ = on_token.send(msg.content);
                }
            }
        }
    })
    .await?;

    Ok(full.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_tags(json: &str) -> Vec<LocalModel> {
        map_tag_models(serde_json::from_str::<TagsResponse>(json).unwrap().models)
    }

    #[test]
    fn maps_a_real_tags_payload_including_details() {
        let models = parse_tags(
            r#"{"models":[{"name":"llama3.2:latest","model":"llama3.2:latest","size":2004158528,
            "details":{"parameter_size":"3B","quantization_level":"Q4_0"},
            "modified_at":"2026-01-02T10:00:00.000000000Z"}]}"#,
        );
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "llama3.2:latest");
        assert_eq!(models[0].size_mb, Some(2005));
        assert_eq!(models[0].parameter_size.as_deref(), Some("3B"));
        assert_eq!(models[0].quantization.as_deref(), Some("Q4_0"));
        assert!(models[0].modified_at.is_some());
    }

    #[test]
    fn tolerates_older_ollama_without_a_details_block() {
        let models = parse_tags(r#"{"models":[{"name":"mistral","size":4000000000}]}"#);
        assert_eq!(models[0].parameter_size, None);
        assert_eq!(models[0].quantization, None);
        assert_eq!(models[0].modified_at, None);
    }

    #[test]
    fn tolerates_a_missing_or_empty_model_list() {
        assert!(parse_tags(r#"{"models":[]}"#).is_empty());
        assert!(parse_tags("{}").is_empty());
    }

    #[test]
    fn rounds_bytes_up_to_megabytes_so_a_model_is_never_shown_as_zero() {
        let models = parse_tags(r#"{"models":[{"name":"tiny","size":1}]}"#);
        assert_eq!(models[0].size_mb, Some(1));
    }

    #[test]
    fn sorts_by_name_so_the_picker_is_stable_across_refreshes() {
        let models = parse_tags(
            r#"{"models":[{"name":"phi3:mini"},{"name":"llama3.2:latest"},{"name":"mistral"}]}"#,
        );
        let names: Vec<&str> = models.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["llama3.2:latest", "mistral", "phi3:mini"]);
    }

    #[test]
    fn reads_the_context_window_from_an_architecture_specific_key() {
        let show: ShowResponse = serde_json::from_str(
            r#"{"model_info":{"general.architecture":"llama","llama.context_length":131072}}"#,
        )
        .unwrap();
        assert_eq!(context_from_show(&show), Some(131072));
    }

    #[test]
    fn reports_no_context_window_when_ollama_does_not_say() {
        let show: ShowResponse = serde_json::from_str("{}").unwrap();
        assert_eq!(context_from_show(&show), None);
        let show: ShowResponse =
            serde_json::from_str(r#"{"model_info":{"general.architecture":"llama"}}"#).unwrap();
        assert_eq!(context_from_show(&show), None);
    }

    #[test]
    fn generate_body_carries_num_ctx_and_the_schema() {
        let body = GenerateRequest {
            model: "llama3.2",
            prompt: "p".to_string(),
            stream: false,
            format: Some(string_list_schema(7)),
            options: Options { num_ctx: 16384 },
        };
        let json = serde_json::to_value(&body).unwrap();
        assert_eq!(json["options"]["num_ctx"], 16384);
        assert_eq!(json["format"]["type"], "array");
        assert_eq!(json["format"]["items"]["type"], "string");
        assert_eq!(json["format"]["maxItems"], 7);
    }

    #[test]
    fn generate_body_omits_format_for_free_text() {
        let body = GenerateRequest {
            model: "llama3.2",
            prompt: "p".to_string(),
            stream: false,
            format: None,
            options: Options { num_ctx: 8192 },
        };
        let json = serde_json::to_value(&body).unwrap();
        assert!(json.get("format").is_none());
        assert_eq!(json["options"]["num_ctx"], 8192);
    }

    #[test]
    fn chat_body_uses_the_same_num_ctx_so_ollama_does_not_reload() {
        let body = ChatRequest {
            model: "llama3.2",
            messages: vec![],
            stream: true,
            options: Options { num_ctx: 16384 },
        };
        assert_eq!(
            serde_json::to_value(&body).unwrap()["options"]["num_ctx"],
            16384
        );
    }

    #[test]
    fn auth_failures_do_not_point_at_a_key_that_ollama_never_sends() {
        let url = "http://localhost:11434/api/chat";
        for code in [401u16, 403] {
            let msg = status_error(
                reqwest::StatusCode::from_u16(code).unwrap(),
                WHAT,
                url,
                PROTOCOL,
            );
            assert!(msg.contains("needs no key"), "{msg}");
            assert!(!msg.contains("clear the key"), "{msg}");
        }
        let other = status_error(
            reqwest::StatusCode::INTERNAL_SERVER_ERROR,
            WHAT,
            url,
            PROTOCOL,
        );
        assert_eq!(other, "Ollama returned HTTP 500 Internal Server Error");
    }

    #[test]
    fn a_404_names_the_url_that_was_called_and_the_protocol_switch() {
        let msg = status_error(
            reqwest::StatusCode::NOT_FOUND,
            WHAT,
            "http://localhost:11434/api/chat",
            PROTOCOL,
        );
        assert!(msg.contains("http://localhost:11434/api/chat"), "{msg}");
        assert!(msg.contains("protocol"), "{msg}");
        assert!(msg.contains("Local API URL"), "{msg}");
        // StatusCode's Display already says "404 Not Found"; saying it twice
        // reads like a bug.
        assert!(!msg.contains("404 at 404"), "{msg}");
    }
}
