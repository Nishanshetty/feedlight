use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tauri::{AppHandle, Manager};
use tauri_plugin_store::StoreExt;

use crate::commands::credentials::read_secret;

/// ElevenLabs defaults used when the user hasn't picked yet. "Rachel" is a
/// preset voice available on every account; Turbo is the cheaper/faster model.
const DEFAULT_ELEVEN_VOICE: &str = "21m00Tcm4TlvDq8ikWAM";
const DEFAULT_ELEVEN_MODEL: &str = "eleven_turbo_v2_5";

/// Used when the user hasn't picked a language yet. There is deliberately no
/// default *voice*: omitting the name lets Google choose one that matches the
/// language, which can't produce a mismatched pair.
const DEFAULT_LANG: &str = "en-US";

/// The user's Google Cloud TTS API key, from the keychain. A missing key is
/// `no_api_key`, which the reader answers by falling back to the system voice.
fn api_key() -> Result<String, String> {
    read_secret("gcp_tts_api_key")
}

#[derive(Deserialize)]
struct GoogleApiError {
    message: String,
}

#[derive(Deserialize)]
struct GoogleApiErrorEnvelope {
    error: GoogleApiError,
}

/// Google puts the useful part ("This voice requires a model name to be
/// specified") inside a JSON envelope; surface that rather than the raw body.
async fn google_error(context: &str, resp: reqwest::Response) -> String {
    let status = resp.status();
    let body = resp.text().await.unwrap_or_default();
    match serde_json::from_str::<GoogleApiErrorEnvelope>(&body) {
        Ok(env) => format!("{context}: {}", env.error.message),
        Err(_) => format!("{context} error {status}: {body}"),
    }
}

// ─── Audio cache ────────────────────────────────────────────────────────────────

/// Upper bound for cached audio. Past it the least recently used files go,
/// down to `CACHE_TARGET_BYTES`, so pruning doesn't run on every write.
const CACHE_MAX_BYTES: u64 = 200 * 1024 * 1024;
const CACHE_TARGET_BYTES: u64 = 160 * 1024 * 1024;

/// Folder for synthesized audio, in the app's cache directory. Everything in
/// it can be regenerated, so any failure here only costs a new request.
fn cache_dir(app: &AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_cache_dir().ok()?.join("tts");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// File name for one piece of audio: everything that changes the sound (engine,
/// voice, model or language, and the text) goes into the hash.
fn cache_key(parts: &[&str]) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for part in parts {
        part.hash(&mut hasher);
        // A separator, so ("ab", "c") and ("a", "bc") hash differently.
        0xffu8.hash(&mut hasher);
    }
    format!("{:016x}.mp3", hasher.finish())
}

/// Cached audio for `key`, marked as just used so pruning keeps it longest.
fn cache_read(dir: &Path, key: &str) -> Option<Vec<u8>> {
    let path = dir.join(key);
    let bytes = std::fs::read(&path).ok()?;
    if let Ok(file) = std::fs::File::options().write(true).open(&path) {
        let _ = file.set_modified(SystemTime::now());
    }
    Some(bytes)
}

fn cache_write(dir: &Path, key: &str, bytes: &[u8]) {
    if std::fs::write(dir.join(key), bytes).is_ok() {
        prune_cache(dir, CACHE_MAX_BYTES, CACHE_TARGET_BYTES);
    }
}

/// When the folder holds more than `max_bytes`, deletes the least recently
/// used files until it holds at most `target_bytes`.
fn prune_cache(dir: &Path, max_bytes: u64, target_bytes: u64) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, u64, PathBuf)> = entries
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            meta.is_file().then(|| {
                (
                    meta.modified().unwrap_or(SystemTime::UNIX_EPOCH),
                    meta.len(),
                    e.path(),
                )
            })
        })
        .collect();
    let mut total: u64 = files.iter().map(|(_, len, _)| len).sum();
    if total <= max_bytes {
        return;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, path) in files {
        if total <= target_bytes {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            total -= len;
        }
    }
}

/// Deletes all cached audio. Part of Factory Reset.
#[tauri::command]
pub async fn clear_tts_cache(app: AppHandle) -> Result<(), String> {
    if let Some(dir) = cache_dir(&app) {
        match std::fs::remove_dir_all(&dir) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Could not clear the audio cache: {e}")),
        }
    }
    Ok(())
}

// ─── System voice (macOS `say`) ─────────────────────────────────────────────────
//
// The webview's Web Speech API only offers Samantha and the novelty voices:
// WebKit hides downloaded voices (Enhanced, Premium) so websites can't use
// them to fingerprint visitors. macOS's `say` can use every installed voice,
// so the free engine asks it for audio instead and plays that like the cloud
// engines do. Another platform would add its own version of these two
// commands; until then the reader falls back to Web Speech there.

/// One installed voice, as `say -v '?'` reports it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct SystemVoice {
    pub name: String,
    /// BCP 47 tag, e.g. "en-US".
    pub lang: String,
}

/// macOS's novelty and legacy MacInTalk voices: sound effects and 1990s
/// robots, never what anyone wants an article read in.
const NOVELTY_VOICES: &[&str] = &[
    "Albert",
    "Bad News",
    "Bahh",
    "Bells",
    "Boing",
    "Bubbles",
    "Cellos",
    "Fred",
    "Good News",
    "Jester",
    "Junior",
    "Kathy",
    "Organ",
    "Ralph",
    "Superstar",
    "Trinoids",
    "Whisper",
    "Wobble",
    "Zarvox",
];

/// Parses `say -v '?'`: one voice per line, "Name   xx_YY    # sample".
/// Names can contain spaces and parentheses ("Evan (Enhanced)"). Eloquence
/// voices ("Eddy (English (US))") and novelty voices are left out.
fn parse_say_voices(output: &str) -> Vec<SystemVoice> {
    output
        .lines()
        .filter_map(|line| {
            let head = line.split(" #").next()?.trim_end();
            let (name, locale) = head.rsplit_once(char::is_whitespace)?;
            let name = name.trim();
            if name.is_empty() || !locale.contains('_') {
                return None;
            }
            if name.ends_with("))") || NOVELTY_VOICES.contains(&name) {
                return None;
            }
            Some(SystemVoice {
                name: name.to_string(),
                lang: locale.replace('_', "-"),
            })
        })
        .collect()
}

/// The installed voices good enough to read with.
#[tauri::command]
pub async fn list_system_voices() -> Result<Vec<SystemVoice>, String> {
    #[cfg(target_os = "macos")]
    {
        let out = tokio::process::Command::new("/usr/bin/say")
            .args(["-v", "?"])
            .output()
            .await
            .map_err(|e| format!("Could not list system voices: {e}"))?;
        if !out.status.success() {
            return Err("Could not list system voices.".to_string());
        }
        Ok(parse_say_voices(&String::from_utf8_lossy(&out.stdout)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("System voices are only available on macOS.".to_string())
    }
}

/// Arguments for `say`: the voice (if one is chosen) and AAC in an .m4a file.
/// The text goes over stdin, never as an argument, so nothing in an article
/// can be read as an option.
fn say_args(voice: Option<&str>, out: &Path) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(v) = voice {
        args.push("-v".to_string());
        args.push(v.to_string());
    }
    args.push("--file-format=m4af".to_string());
    args.push("--data-format=aac".to_string());
    args.push("-o".to_string());
    args.push(out.to_string_lossy().into_owned());
    args
}

/// Speaks `text` with a system voice into audio (base64 .m4a). `voice` is a
/// name from `list_system_voices`; none means the macOS default voice.
#[tauri::command]
pub async fn synthesize_speech_system(
    text: String,
    voice: Option<String>,
    app: AppHandle,
) -> Result<String, String> {
    let text = text.trim().to_string();
    if text.is_empty() {
        return Err("Text is empty".to_string());
    }
    let voice = voice.filter(|v| !v.trim().is_empty() && !v.starts_with('-'));

    let cache = cache_dir(&app);
    let audio_key = cache_key(&["system", voice.as_deref().unwrap_or(""), &text]);
    if let Some(bytes) = cache.as_deref().and_then(|d| cache_read(d, &audio_key)) {
        return Ok(STANDARD.encode(bytes));
    }

    let bytes = run_say(&text, voice.as_deref()).await?;
    if let Some(dir) = &cache {
        cache_write(dir, &audio_key, &bytes);
    }
    Ok(STANDARD.encode(&bytes))
}

#[cfg(target_os = "macos")]
async fn run_say(text: &str, voice: Option<&str>) -> Result<Vec<u8>, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    use tokio::io::AsyncWriteExt;

    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let out = std::env::temp_dir().join(format!(
        "feedlight-say-{}-{}.m4a",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));

    let mut child = tokio::process::Command::new("/usr/bin/say")
        .args(say_args(voice, &out))
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start the system voice: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(text.as_bytes())
            .await
            .map_err(|e| format!("Could not send text to the system voice: {e}"))?;
    }
    let result = child
        .wait_with_output()
        .await
        .map_err(|e| format!("The system voice failed: {e}"))?;
    let bytes = if result.status.success() {
        std::fs::read(&out).map_err(|e| format!("Could not read the system voice's audio: {e}"))
    } else {
        let err = String::from_utf8_lossy(&result.stderr).trim().to_string();
        Err(if err.is_empty() {
            "The system voice failed.".to_string()
        } else {
            format!("The system voice failed: {err}")
        })
    };
    let _ = std::fs::remove_file(&out);
    bytes
}

#[cfg(not(target_os = "macos"))]
async fn run_say(_text: &str, _voice: Option<&str>) -> Result<Vec<u8>, String> {
    Err("System voices are only available on macOS.".to_string())
}

/// Google language codes for article languages declared without a region
/// ("de" rather than "de-DE"). Google needs a full code; a language missing
/// here is read in the Settings language instead.
const GOOGLE_DEFAULT_REGIONS: &[(&str, &str)] = &[
    ("ar", "ar-XA"),
    ("da", "da-DK"),
    ("de", "de-DE"),
    ("en", "en-US"),
    ("es", "es-ES"),
    ("fi", "fi-FI"),
    ("fr", "fr-FR"),
    ("hi", "hi-IN"),
    ("it", "it-IT"),
    ("ja", "ja-JP"),
    ("ko", "ko-KR"),
    ("nb", "nb-NO"),
    ("nl", "nl-NL"),
    ("no", "nb-NO"),
    ("pl", "pl-PL"),
    ("pt", "pt-BR"),
    ("ru", "ru-RU"),
    ("sv", "sv-SE"),
    ("tr", "tr-TR"),
    ("uk", "uk-UA"),
    ("zh", "cmn-CN"),
];

fn lang_base(tag: &str) -> String {
    tag.trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_lowercase()
}

/// The language to synthesize in: the Settings language unless the article
/// declares a different one that Google can be asked for.
fn google_language(settings_lang: &str, article_lang: Option<&str>) -> String {
    let Some(article) = article_lang.map(str::trim).filter(|l| !l.is_empty()) else {
        return settings_lang.to_string();
    };
    let base = lang_base(article);
    if base == lang_base(settings_lang) {
        return settings_lang.to_string();
    }
    if article.contains(['-', '_']) {
        return article.replace('_', "-");
    }
    GOOGLE_DEFAULT_REGIONS
        .iter()
        .find(|(b, _)| *b == base)
        .map(|(_, code)| code.to_string())
        .unwrap_or_else(|| settings_lang.to_string())
}

/// Largest piece of text sent in one synthesis request. Google rejects input
/// over 5,000 bytes; ElevenLabs' limits are higher, and one value keeps both
/// safe. Leaves room for the trimming and joining around it.
const MAX_CHUNK_BYTES: usize = 4500;

/// Splits text into pieces of at most `max_bytes`, preferring sentence ends,
/// then spaces, and only as a last resort the middle of a word. Text that fits
/// comes back as one piece. The pieces' audio is joined back together, so a
/// long paragraph plays as one instead of failing.
fn split_for_tts(text: &str, max_bytes: usize) -> Vec<String> {
    let text = text.trim();
    if text.len() <= max_bytes {
        return vec![text.to_string()];
    }

    // Sentences, each keeping its closing punctuation and following space.
    let mut sentences: Vec<&str> = Vec::new();
    // Latin-script sentences end at punctuation followed by a space; CJK ones
    // end at their full-width punctuation, which has no space after it.
    let mut start = 0;
    let mut prev: Option<char> = None;
    for (i, c) in text.char_indices() {
        let boundary = match prev {
            Some('.' | '!' | '?' | '…') => c.is_whitespace(),
            Some('。' | '！' | '？') => true,
            _ => false,
        };
        if boundary && i > start {
            sentences.push(&text[start..i]);
            start = i;
        }
        prev = Some(c);
    }
    sentences.push(&text[start..]);

    let mut chunks: Vec<String> = Vec::new();
    let mut current = String::new();
    for sentence in sentences {
        if current.len() + sentence.len() <= max_bytes {
            current.push_str(sentence);
            continue;
        }
        if !current.trim().is_empty() {
            chunks.push(current.trim().to_string());
        }
        current = String::new();
        if sentence.len() <= max_bytes {
            current.push_str(sentence);
        } else {
            // One sentence longer than a whole chunk: split it at spaces.
            for word in split_words(sentence, max_bytes) {
                if current.len() + word.len() > max_bytes && !current.trim().is_empty() {
                    chunks.push(current.trim().to_string());
                    current = String::new();
                }
                current.push_str(&word);
            }
        }
    }
    if !current.trim().is_empty() {
        chunks.push(current.trim().to_string());
    }
    chunks
}

/// Words with their trailing space; a word longer than `max_bytes` is cut at
/// character boundaries.
fn split_words(sentence: &str, max_bytes: usize) -> Vec<String> {
    let mut words = Vec::new();
    for word in sentence.split_inclusive(char::is_whitespace) {
        if word.len() <= max_bytes {
            words.push(word.to_string());
            continue;
        }
        let mut piece = String::new();
        for c in word.chars() {
            if piece.len() + c.len_utf8() > max_bytes {
                words.push(std::mem::take(&mut piece));
            }
            piece.push(c);
        }
        if !piece.is_empty() {
            words.push(piece);
        }
    }
    words
}

#[derive(Deserialize)]
struct TtsResponse {
    #[serde(rename = "audioContent")]
    audio_content: String,
}

/// A Google Cloud TTS voice, as returned by the `voices.list` endpoint and
/// surfaced to the voice picker in Settings.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Voice {
    name: String,
    language_codes: Vec<String>,
    ssml_gender: String,
    #[serde(default)]
    natural_sample_rate_hertz: Option<u32>,
}

#[derive(Deserialize)]
struct VoicesResponse {
    #[serde(default)]
    voices: Vec<Voice>,
}

/// Whether a voice can be synthesized through `text:synthesize` with an API key.
///
/// `voices.list` also returns Gemini-TTS voices — bare star names like
/// "Achernar" — which reject that call with "This voice requires a model name to
/// be specified", and which route through Vertex AI even when a model is given,
/// so an API key can't reach them at all. Every addressable voice is named
/// `{languageCode}-…` (`en-US-Neural2-F`, `en-US-Chirp3-HD-Achernar`), so the
/// prefix is the discriminator. Structural rather than a denylist, so voices
/// Google adds later are classified without a code change.
fn is_addressable(voice: &Voice) -> bool {
    voice
        .language_codes
        .iter()
        .any(|code| voice.name.starts_with(&format!("{code}-")))
}

/// Lists the Google Cloud TTS voices available to the user's API key.
#[tauri::command]
pub async fn list_tts_voices() -> Result<Vec<Voice>, String> {
    let key = api_key()?;
    let client = reqwest::Client::new();
    let resp = client
        .get("https://texttospeech.googleapis.com/v1/voices")
        .query(&[("key", key.as_str())])
        .send()
        .await
        .map_err(|e| format!("Voices request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(google_error("Voices", resp).await);
    }

    let parsed: VoicesResponse = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse voices response: {e}"))?;

    // Offering a voice that can't be synthesized is worse than not offering it:
    // picking one breaks read-aloud with a raw 400 and no way to tell why.
    Ok(parsed.voices.into_iter().filter(is_addressable).collect())
}

/// Synthesizes text to MP3 using Google Cloud TTS and the user's API key,
/// returning base64-encoded audio. The selected voice (and its language code)
/// are read from the settings store; both fall back to a US English default.
#[tauri::command]
pub async fn synthesize_speech(
    text: String,
    lang: Option<String>,
    app: AppHandle,
) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("Text is empty".to_string());
    }

    let key = api_key()?;

    let store = app
        .store("settings.json")
        .map_err(|e| format!("Store error: {e}"))?;
    let settings_lang = store
        .get("tts_voice_lang")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_LANG.to_string());
    // An article in another language is read in that language; Google then
    // picks the voice, since the saved one only speaks the Settings language.
    let lang = google_language(&settings_lang, lang.as_deref());
    // A voice saved before the picker was filtered may be one of the Gemini
    // names, and a voice only ever belongs to one language, so a saved voice can
    // also disagree with the saved language. Either way, drop the name and let
    // Google pick for the requested language: sending a mismatched pair is a
    // 400 ("language code doesn't match the voice"), and falling back to a fixed
    // English voice would silently override the user's language.
    let voice = store
        .get("tts_voice")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .filter(|s| s.starts_with(&format!("{lang}-")));

    let voice_json = match &voice {
        Some(name) => serde_json::json!({ "languageCode": lang, "name": name }),
        None => serde_json::json!({ "languageCode": lang }),
    };

    let cache = cache_dir(&app);
    let audio_key = cache_key(&["google", &lang, voice.as_deref().unwrap_or(""), text.trim()]);
    if let Some(bytes) = cache.as_deref().and_then(|d| cache_read(d, &audio_key)) {
        return Ok(STANDARD.encode(bytes));
    }

    let client = reqwest::Client::new();
    let chunks = split_for_tts(&text, MAX_CHUNK_BYTES);
    let mut audio: Vec<u8> = Vec::new();
    for chunk in &chunks {
        let body = serde_json::json!({
            "input": { "text": chunk },
            "voice": voice_json,
            "audioConfig": { "audioEncoding": "MP3" }
        });
        let resp = client
            .post("https://texttospeech.googleapis.com/v1/text:synthesize")
            .query(&[("key", key.as_str())])
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("TTS API request failed: {e}"))?;

        if !resp.status().is_success() {
            return Err(google_error("Read-aloud", resp).await);
        }

        let tts: TtsResponse = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse TTS response: {e}"))?;
        // Google returns the audio base64-encoded; pieces are decoded and
        // joined (MP3 frames concatenate).
        let bytes = STANDARD
            .decode(tts.audio_content)
            .map_err(|e| format!("Invalid audio from Google: {e}"))?;
        audio.extend_from_slice(&bytes);
    }
    if let Some(dir) = &cache {
        cache_write(dir, &audio_key, &audio);
    }
    Ok(STANDARD.encode(&audio))
}

// ─── ElevenLabs ─────────────────────────────────────────────────────────────────

/// The user's ElevenLabs API key, from the keychain (`no_api_key` if missing).
fn elevenlabs_key() -> Result<String, String> {
    read_secret("elevenlabs_api_key")
}

/// An ElevenLabs voice, surfaced to the voice picker in Settings.
#[derive(Serialize, Deserialize)]
pub struct ElevenVoice {
    voice_id: String,
    name: String,
    #[serde(default)]
    category: Option<String>,
}

#[derive(Deserialize)]
struct ElevenVoicesResponse {
    #[serde(default)]
    voices: Vec<ElevenVoice>,
}

/// Lists the ElevenLabs voices available to the user's API key.
#[tauri::command]
pub async fn list_elevenlabs_voices() -> Result<Vec<ElevenVoice>, String> {
    let key = elevenlabs_key()?;
    let client = reqwest::Client::new();
    let resp = client
        .get("https://api.elevenlabs.io/v1/voices")
        .header("xi-api-key", key)
        .send()
        .await
        .map_err(|e| format!("Voices request failed: {e}"))?;

    if !resp.status().is_success() {
        let status = resp.status();
        let body = resp.text().await.unwrap_or_default();
        return Err(format!("ElevenLabs voices error {status}: {body}"));
    }

    let parsed: ElevenVoicesResponse = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse voices response: {e}"))?;
    Ok(parsed.voices)
}

/// Synthesizes text to MP3 using ElevenLabs and the user's API key, returning
/// base64-encoded audio. Voice id and model are read from the settings store,
/// each falling back to a sensible default.
#[tauri::command]
pub async fn synthesize_speech_elevenlabs(text: String, app: AppHandle) -> Result<String, String> {
    if text.trim().is_empty() {
        return Err("Text is empty".to_string());
    }

    let key = elevenlabs_key()?;

    let store = app
        .store("settings.json")
        .map_err(|e| format!("Store error: {e}"))?;
    let voice_id = store
        .get("elevenlabs_voice_id")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ELEVEN_VOICE.to_string());
    let model = store
        .get("elevenlabs_model")
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_ELEVEN_MODEL.to_string());

    let cache = cache_dir(&app);
    let audio_key = cache_key(&["elevenlabs", &voice_id, &model, text.trim()]);
    if let Some(bytes) = cache.as_deref().and_then(|d| cache_read(d, &audio_key)) {
        return Ok(STANDARD.encode(bytes));
    }

    let client = reqwest::Client::new();
    let mut audio: Vec<u8> = Vec::new();
    for chunk in split_for_tts(&text, MAX_CHUNK_BYTES) {
        let body = serde_json::json!({
            "text": chunk,
            "model_id": model,
        });
        let resp = client
            .post(format!(
                "https://api.elevenlabs.io/v1/text-to-speech/{voice_id}"
            ))
            .header("xi-api-key", &key)
            .query(&[("output_format", "mp3_44100_128")])
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("TTS API request failed: {e}"))?;

        if !resp.status().is_success() {
            let status = resp.status();
            let err_body = resp.text().await.unwrap_or_default();
            return Err(format!("ElevenLabs TTS error {status}: {err_body}"));
        }

        // ElevenLabs returns raw MP3 bytes; pieces are joined, then base64-encoded
        // for the webview <audio>.
        let bytes = resp
            .bytes()
            .await
            .map_err(|e| format!("Failed to read audio: {e}"))?;
        audio.extend_from_slice(&bytes);
    }
    if let Some(dir) = &cache {
        cache_write(dir, &audio_key, &audio);
    }
    Ok(STANDARD.encode(&audio))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_say_voices_with_spaces_and_parentheses_in_names() {
        let out = "Ava                 en_US    # Hello! My name is Ava.\n\
Evan (Enhanced)     en_US    # Hello! My name is Evan.\n\
Piya                bn_IN    # হ্যালো! আমার নাম পিয়া।\n\
Bad News            en_US    # Hello! My name is Bad News.\n\
Eddy (English (US)) en_US    # Hello! My name is Eddy.\n\
Kathy               en_US    # Hello! My name is Kathy.\n\
\n\
garbage line\n";
        assert_eq!(
            parse_say_voices(out),
            vec![
                SystemVoice {
                    name: "Ava".into(),
                    lang: "en-US".into()
                },
                SystemVoice {
                    name: "Evan (Enhanced)".into(),
                    lang: "en-US".into()
                },
                SystemVoice {
                    name: "Piya".into(),
                    lang: "bn-IN".into()
                },
            ]
        );
    }

    #[test]
    fn say_gets_the_voice_and_an_aac_file_but_never_the_text() {
        let out = Path::new("/tmp/x.m4a");
        assert_eq!(
            say_args(Some("Evan (Enhanced)"), out),
            [
                "-v",
                "Evan (Enhanced)",
                "--file-format=m4af",
                "--data-format=aac",
                "-o",
                "/tmp/x.m4a"
            ]
        );
        assert_eq!(say_args(None, out)[0], "--file-format=m4af");
    }

    #[cfg(target_os = "macos")]
    #[tokio::test]
    async fn say_produces_audio_on_this_mac() {
        let bytes = run_say("Test.", None).await.unwrap();
        // An .m4a file starts with an `ftyp` box.
        assert_eq!(&bytes[4..8], b"ftyp");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("feedlight-tts-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn the_cache_key_changes_with_anything_that_changes_the_sound() {
        let base = cache_key(&["google", "en-US", "voice", "Hello"]);
        assert_eq!(base, cache_key(&["google", "en-US", "voice", "Hello"]));
        assert_ne!(base, cache_key(&["google", "de-DE", "voice", "Hello"]));
        assert_ne!(base, cache_key(&["google", "en-US", "other", "Hello"]));
        assert_ne!(base, cache_key(&["google", "en-US", "voice", "Hello!"]));
        assert_ne!(base, cache_key(&["elevenlabs", "en-US", "voice", "Hello"]));
        assert_ne!(cache_key(&["ab", "c"]), cache_key(&["a", "bc"]));
        assert!(base.ends_with(".mp3"));
    }

    #[test]
    fn cached_audio_reads_back() {
        let dir = temp_dir("roundtrip");
        cache_write(&dir, "a.mp3", b"audio");
        assert_eq!(cache_read(&dir, "a.mp3").as_deref(), Some(&b"audio"[..]));
        assert_eq!(cache_read(&dir, "missing.mp3"), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pruning_deletes_the_least_recently_used_files_first() {
        let dir = temp_dir("prune");
        let now = SystemTime::now();
        for (i, name) in ["old.mp3", "mid.mp3", "new.mp3"].iter().enumerate() {
            let path = dir.join(name);
            std::fs::write(&path, vec![0u8; 10]).unwrap();
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(now - std::time::Duration::from_secs(100 - i as u64 * 10))
                .unwrap();
        }
        // 30 bytes stored: under the limit nothing goes.
        prune_cache(&dir, 30, 15);
        assert!(dir.join("old.mp3").exists());
        // Over it, the oldest go until at most 15 bytes are left.
        prune_cache(&dir, 25, 15);
        assert!(!dir.join("old.mp3").exists());
        assert!(!dir.join("mid.mp3").exists());
        assert!(dir.join("new.mp3").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn keeps_the_settings_language_for_unknown_or_matching_articles() {
        assert_eq!(google_language("en-GB", None), "en-GB");
        assert_eq!(google_language("en-GB", Some("  ")), "en-GB");
        assert_eq!(google_language("en-GB", Some("en")), "en-GB");
        assert_eq!(google_language("en-GB", Some("en-US")), "en-GB");
    }

    #[test]
    fn switches_to_the_article_language_when_it_differs() {
        assert_eq!(google_language("en-US", Some("de-AT")), "de-AT");
        assert_eq!(google_language("en-US", Some("pt_PT")), "pt-PT");
        assert_eq!(google_language("en-US", Some("de")), "de-DE");
        assert_eq!(google_language("en-US", Some("zh")), "cmn-CN");
    }

    #[test]
    fn falls_back_to_settings_for_a_bare_language_google_lacks_a_default_for() {
        assert_eq!(google_language("en-US", Some("xx")), "en-US");
    }

    #[test]
    fn short_text_is_one_piece() {
        assert_eq!(split_for_tts("  Hello there.  ", 100), ["Hello there."]);
    }

    #[test]
    fn long_text_splits_at_sentence_ends_within_the_limit() {
        let text = "One two three. Four five six. Seven eight nine.";
        let chunks = split_for_tts(text, 30);
        assert_eq!(
            chunks,
            ["One two three. Four five six.", "Seven eight nine."]
        );
        assert!(chunks.iter().all(|c| c.len() <= 30));
    }

    #[test]
    fn a_sentence_longer_than_the_limit_splits_at_spaces() {
        let text = "alpha beta gamma delta epsilon zeta eta theta";
        let chunks = split_for_tts(text, 20);
        assert!(chunks.iter().all(|c| c.len() <= 20), "{chunks:?}");
        assert_eq!(chunks.join(" "), text);
    }

    #[test]
    fn a_word_longer_than_the_limit_is_cut_without_breaking_characters() {
        let text = "ééééééééééééééé"; // 30 bytes, no spaces
        let chunks = split_for_tts(text, 8);
        assert!(chunks.iter().all(|c| c.len() <= 8), "{chunks:?}");
        assert_eq!(chunks.concat(), text);
    }

    #[test]
    fn nothing_is_lost_when_splitting() {
        let sentence = "This is a sentence of moderate length. ";
        let text = sentence.repeat(200);
        let chunks = split_for_tts(&text, MAX_CHUNK_BYTES);
        assert!(chunks.len() > 1);
        assert!(chunks.iter().all(|c| c.len() <= MAX_CHUNK_BYTES));
        let rejoined: String = chunks.join(" ");
        assert_eq!(
            rejoined.split_whitespace().count(),
            text.split_whitespace().count()
        );
    }

    #[test]
    fn handles_cjk_sentence_ends() {
        let chunks = split_for_tts("今日は晴れです。明日は雨です。", 25);
        assert_eq!(chunks, ["今日は晴れです。", "明日は雨です。"]);
    }
}
