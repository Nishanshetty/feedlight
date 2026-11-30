use base64::{engine::general_purpose::STANDARD, Engine as _};
use security_framework::passwords::get_generic_password;
use serde::{Deserialize, Serialize};
use tauri::AppHandle;
use tauri_plugin_store::StoreExt;

const SERVICE: &str = "app.feedlight";
const ERR_NOT_FOUND: i32 = -25300; // errSecItemNotFound

/// ElevenLabs defaults used when the user hasn't picked yet. "Rachel" is a
/// preset voice available on every account; Turbo is the cheaper/faster model.
const DEFAULT_ELEVEN_VOICE: &str = "21m00Tcm4TlvDq8ikWAM";
const DEFAULT_ELEVEN_MODEL: &str = "eleven_turbo_v2_5";

/// Sentinel error the frontend matches on to fall back to the system voice /
/// prompt the user to add a key in Settings. Keep this string stable.
const ERR_NO_KEY: &str = "no_api_key";

/// Used when the user hasn't picked a language yet. There is deliberately no
/// default *voice*: omitting the name lets Google choose one that matches the
/// language, which can't produce a mismatched pair.
const DEFAULT_LANG: &str = "en-US";

/// Reads the user's Google Cloud TTS API key from the system keychain.
fn api_key() -> Result<String, String> {
    match get_generic_password(SERVICE, "gcp_tts_api_key") {
        Ok(bytes) => {
            let key = String::from_utf8(bytes).map_err(|e| format!("Key encoding error: {e}"))?;
            if key.trim().is_empty() {
                Err(ERR_NO_KEY.to_string())
            } else {
                Ok(key)
            }
        }
        Err(e) if e.code() == ERR_NOT_FOUND => Err(ERR_NO_KEY.to_string()),
        Err(e) => Err(format!("Keychain error: {e}")),
    }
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
        // Google returns the audio base64-encoded. A single piece passes straight
        // through; several are decoded and joined (MP3 frames concatenate).
        if chunks.len() == 1 {
            return Ok(tts.audio_content);
        }
        let bytes = STANDARD
            .decode(tts.audio_content)
            .map_err(|e| format!("Invalid audio from Google: {e}"))?;
        audio.extend_from_slice(&bytes);
    }
    Ok(STANDARD.encode(&audio))
}

// ─── ElevenLabs ─────────────────────────────────────────────────────────────────

/// Reads the user's ElevenLabs API key from the system keychain.
fn elevenlabs_key() -> Result<String, String> {
    match get_generic_password(SERVICE, "elevenlabs_api_key") {
        Ok(bytes) => {
            let key = String::from_utf8(bytes).map_err(|e| format!("Key encoding error: {e}"))?;
            if key.trim().is_empty() {
                Err(ERR_NO_KEY.to_string())
            } else {
                Ok(key)
            }
        }
        Err(e) if e.code() == ERR_NOT_FOUND => Err(ERR_NO_KEY.to_string()),
        Err(e) => Err(format!("Keychain error: {e}")),
    }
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
    Ok(STANDARD.encode(&audio))
}

#[cfg(test)]
mod tests {
    use super::*;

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
