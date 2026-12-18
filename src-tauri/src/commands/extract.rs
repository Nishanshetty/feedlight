use std::net::IpAddr;
use url::Url;

/// Fallback User-Agent, only used when the WebView does not provide its own
/// (rare: the frontend passes `navigator.userAgent` for every fetch, so this
/// is mostly a safety net for non-WebView callers).
///
/// Keep this a *current* Chrome version: heise.de runs a TollBit/Varnish rule
/// that hard-blocks the old UA `Chrome/124.0.0.0` (307 -> tollbit.heise.de ->
/// 402). Do not downgrade it without testing heise.de again. The 402/tollbit
/// block fallback stays as a safety net for whatever UA actually arrives.
///
/// Bumping: every few months (a few Chrome majors behind current), update the
/// version here. The `user_agent_chrome_is_recent_enough_for_tollbit_sites`
/// floor (>= 131) only needs raising if a version is found to be blocked.
/// Deriving it from the build machine's Chrome (build.rs) was rejected: CI and
/// machines without Chrome would silently bake in stale or missing versions.
const BROWSER_USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) \
     AppleWebKit/537.36 (KHTML, like Gecko) \
     Chrome/131.0.0.0 Safari/537.36";

const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);
const MAX_REDIRECTS: usize = 5;
const MAX_BODY_BYTES: usize = 10 * 1024 * 1024;

/// Friendly message for the case where the site rejects our fetch attempt
/// outright, e.g. heise.de's TollBit rule or other paywall/bot protection.
/// `{}` is filled with "article" or "image".
const BLOCKED_TEMPLATE: &str = "Site blocked the {} fetch (paywall or bot protection)";

fn blocked_message(what: &str) -> String {
    BLOCKED_TEMPLATE.replace("{}", what)
}

/// True if this host looks like a TollBit paywall host (`tollbit.`-prefixed
/// subdomains of anything, or hosts on tollbit.com itself).
fn is_tollbit_host(host: &str) -> bool {
    host.starts_with("tollbit.") || host.ends_with(".tollbit.com") || host == "tollbit.com"
}

/// Validates a redirect hop. Re-validate every hop: a 302 to a local/LAN
/// address must not slip past the check done on the initial URL (SSRF), and
/// TollBit hosts mean the article is blocked.
fn check_redirect(url: &Url, what: &str) -> Result<(), String> {
    if url.host_str().is_some_and(is_tollbit_host) {
        return Err(blocked_message(what));
    }
    validate_url(url.as_str())
}

fn redirect_policy(what: &'static str) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        // `previous()` includes the initial URL, so this mirrors `Policy::limited`.
        if attempt.previous().len() > MAX_REDIRECTS {
            return attempt.error(format!("Too many redirects ({MAX_REDIRECTS})"));
        }
        if let Err(e) = check_redirect(attempt.url(), what) {
            return attempt.error(e);
        }
        attempt.follow()
    })
}

/// reqwest's Display hides the cause behind generic text for redirect and
/// timeout errors, so surface the source-chain message when available.
fn map_send_error(e: reqwest::Error, what: &str) -> String {
    if e.is_timeout() {
        return format!("Timed out fetching {what}");
    }
    if e.is_redirect() {
        return format!("Failed to fetch {what}: {}", source_chain_message(&e));
    }
    format!("Failed to fetch {what}: {e}")
}

/// Resolve the UA to use: prefer the WebView's own UA (a realistic
/// Safari/WebKit string that bot protection typically lets through — a
/// deliberate user decision to send it for *all* fetches, not just blocked
/// sites), fall back to the pinned Chrome constant when none is given or it
/// is blank.
fn resolve_user_agent(user_agent: Option<&str>) -> &str {
    user_agent
        .filter(|ua| !ua.is_empty())
        .unwrap_or(BROWSER_USER_AGENT)
}

fn build_client(user_agent: Option<&str>, what: &'static str) -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(resolve_user_agent(user_agent))
        .timeout(REQUEST_TIMEOUT)
        .redirect(redirect_policy(what))
        .build()
        .map_err(|e| e.to_string())
}

/// Whether the response declares a Western charset the cp1252 table covers.
/// Only used when the bytes are not valid UTF-8; anything else (or no
/// charset) falls back to lossy UTF-8, so a single corrupt byte in a UTF-8
/// page doesn't garble every accent on the site.
fn wants_cp1252_family(content_type: Option<&str>) -> bool {
    let Some(ct) = content_type else {
        return false;
    };
    let charset = ct
        .split(';')
        .map(str::trim)
        .find_map(|part| part.strip_prefix("charset="))
        .unwrap_or("");
    matches!(
        charset
            .trim_matches('"')
            .to_ascii_lowercase()
            .replace(['-', '_'], "")
            .as_str(),
        "iso88591" | "latin1" | "windows1252" | "cp1252"
    )
}

/// Decodes an HTML body. Valid UTF-8 passes through unchanged. Otherwise,
/// when the response declares a Western charset (ISO-8859-1 / latin1 /
/// windows-1252), a documented cp1252 mapping: most legacy European pages
/// declare ISO-8859-1 but emit cp1252 punctuation, so map 0x80–0x9F through
/// the cp1252 table (undefined slots → U+FFFD) and 0xA0–0xFF as Latin-1.
/// Everything else decodes lossily as UTF-8 (never fails the fetch).
fn decode_response_text(bytes: &[u8], western_charset: bool) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    if !western_charset {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    const CP1252_HIGH: [char; 32] = [
        '€', '\u{fffd}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{fffd}', 'Ž',
        '\u{fffd}', '\u{fffd}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ',
        '\u{fffd}', 'ž', 'Ÿ',
    ];
    bytes
        .iter()
        .map(|b| match b {
            0x00..=0x7f | 0xa0..=0xff => *b as char,
            _ => CP1252_HIGH[(*b - 0x80) as usize],
        })
        .collect()
}

/// reqwest hides the underlying cause behind generic Display text for
/// connect/redirect/timeout/body errors; surface the first source instead.
fn source_chain_message(e: &(dyn std::error::Error + 'static)) -> String {
    std::error::Error::source(e)
        .map(|s| s.to_string())
        .unwrap_or_else(|| e.to_string())
}

fn is_blocked_status(status: reqwest::StatusCode) -> bool {
    status == reqwest::StatusCode::PAYMENT_REQUIRED
}

/// Streaming read with a running cap, so a lying Content-Length can't blow
/// up memory.
fn content_length_over_cap(content_length: Option<u64>) -> bool {
    content_length.is_some_and(|len| len > MAX_BODY_BYTES as u64)
}

async fn read_capped(response: &mut reqwest::Response, what: &str) -> Result<Vec<u8>, String> {
    if content_length_over_cap(response.content_length()) {
        return Err(format!("{what} too large"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("Failed to read {what}: {}", source_chain_message(&e)))?
    {
        bytes.extend_from_slice(&chunk);
        if bytes.len() > MAX_BODY_BYTES {
            return Err(format!("{what} too large"));
        }
    }
    Ok(bytes)
}

fn is_private_ip(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(ipv4) => {
            let o = ipv4.octets();
            o[0] == 127
                || o[0] == 10
                || o[0] == 0
                || (o[0] == 172 && o[1] >= 16 && o[1] <= 31)
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 169 && o[1] == 254)
        }
        IpAddr::V6(ipv6) => {
            // `http://[::ffff:127.0.0.1]/` parses as IPv6, and `is_loopback()`
            // does not look through the IPv4-mapped prefix. Send those through
            // the V4 rules instead of judging them as plain v6 segments.
            if let Some(mapped) = ipv6.to_ipv4_mapped() {
                return is_private_ip(&IpAddr::V4(mapped));
            }

            ipv6.is_loopback()
                || ipv6.is_unspecified()
                || (ipv6.segments()[0] & 0xfe00) == 0xfc00
                || (ipv6.segments()[0] & 0xffc0) == 0xfe80
        }
    }
}

fn validate_url(raw: &str) -> Result<(), String> {
    let parsed = Url::parse(raw).map_err(|_| "Invalid URL".to_string())?;

    if parsed.scheme() != "http" && parsed.scheme() != "https" {
        return Err("Only http and https URLs are allowed".to_string());
    }

    let host = parsed
        .host_str()
        .ok_or_else(|| "URL has no host".to_string())?
        .to_lowercase();

    // `Url::host_str()` keeps the brackets around IPv6 literals (`"[::1]"`),
    // which would otherwise slip past both the name check and IpAddr parsing.
    let host = host
        .strip_prefix('[')
        .and_then(|h| h.strip_suffix(']'))
        .unwrap_or(&host);

    if host == "localhost" || host == "::1" {
        return Err("Access to local addresses is not allowed".to_string());
    }

    if let Ok(ip) = host.parse::<IpAddr>() {
        if is_private_ip(&ip) {
            return Err("Access to private IP addresses is not allowed".to_string());
        }
    }

    Ok(())
}

/// What a fetched link turned out to be. Each kind has its own handler in
/// `fetch_article_html`; supporting a new type means a new variant here, a
/// rule in `detect_kind` and a handler there.
#[derive(Debug, PartialEq)]
enum DocKind {
    Html,
    Pdf,
    /// Plain text, Markdown, JSON, source code: shown as-is.
    Text,
    /// Carries the image MIME type (png, jpeg, gif or webp).
    Image(String),
    /// Carries the MIME type for the error message.
    Unsupported(String),
}

/// The body as the frontend gets it: `{ kind, body }`. For a PDF, `body` is
/// the extracted plain text; for an image, a URL the reader can put in `src`.
#[derive(serde::Serialize, Debug, PartialEq)]
#[serde(tag = "kind", content = "body", rename_all = "lowercase")]
pub enum FetchedArticle {
    Html(String),
    Pdf(String),
    Text(String),
    Image(String),
}

/// Some PDF writers put junk before the header; readers accept it within the
/// first 1 KiB, so look there too.
fn looks_like_pdf(bytes: &[u8]) -> bool {
    let head = &bytes[..bytes.len().min(1024)];
    head.windows(5).any(|w| w == b"%PDF-")
}

fn looks_like_html(bytes: &[u8]) -> bool {
    bytes
        .iter()
        .find(|b| !b.is_ascii_whitespace())
        .is_some_and(|b| *b == b'<')
}

/// The image formats the reader shows, recognised by their magic bytes. SVG
/// is left out on purpose: it is a document that can carry scripts.
fn sniff_image(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Decides how to read a response. The bytes win over the header, because
/// servers often send PDFs and images as `application/octet-stream` or even
/// `text/html`.
fn detect_kind(content_type: Option<&str>, bytes: &[u8]) -> DocKind {
    if looks_like_pdf(bytes) {
        return DocKind::Pdf;
    }
    if let Some(mime) = sniff_image(bytes) {
        return DocKind::Image(mime.to_string());
    }
    let mime = content_type
        .and_then(|ct| ct.split(';').next())
        .map(|m| m.trim().to_ascii_lowercase())
        .unwrap_or_default();
    match mime.as_str() {
        "application/pdf" => DocKind::Pdf,
        "image/png" | "image/jpeg" | "image/gif" | "image/webp" => DocKind::Image(mime),
        // Before the xml rule below, which would otherwise take it.
        "image/svg+xml" => DocKind::Unsupported(mime),
        // No type, or an HTML/XML flavour: treat as a web page.
        "" => DocKind::Html,
        m if m.contains("html") || m.contains("xml") => DocKind::Html,
        "application/octet-stream" if looks_like_html(bytes) => DocKind::Html,
        // Text a person can read as-is. A server that labels a web page as
        // text/plain still gets the web page treatment.
        m if m.starts_with("text/") || m.contains("json") || m.contains("javascript") => {
            if looks_like_html(bytes) {
                DocKind::Html
            } else {
                DocKind::Text
            }
        }
        _ => DocKind::Unsupported(mime),
    }
}

/// Where the reader should load an image from. An https image loads from its
/// own URL (the CSP allows `img-src https:`), which also keeps a saved copy
/// small; anything else is inlined as a `data:` URL from the bytes we have.
fn image_src(final_url: &Url, mime: &str, bytes: &[u8]) -> String {
    use base64::Engine as _;
    if final_url.scheme() == "https" {
        return final_url.to_string();
    }
    format!(
        "data:{mime};base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

/// Fetches a link and returns it in a form the reader can show, bypassing CORS
/// restrictions in the WebView. Web pages come back as HTML for
/// @mozilla/readability, PDFs as extracted text, text files as-is and images
/// as a URL to display. With `html_only` (link previews) anything but a web
/// page is an error, so a hover never pays for PDF extraction.
#[tauri::command]
pub async fn fetch_article_html(
    url: String,
    user_agent: Option<String>,
    html_only: Option<bool>,
) -> Result<FetchedArticle, String> {
    validate_url(&url)?;

    let client = build_client(user_agent.as_deref(), "article")?;

    let mut response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| map_send_error(e, "article"))?;

    if is_blocked_status(response.status()) {
        return Err(blocked_message("article"));
    }

    if !response.status().is_success() {
        return Err(format!("Server returned HTTP {}", response.status()));
    }

    let bytes = read_capped(&mut response, "Article").await?;

    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok());
    let western = wants_cp1252_family(content_type);
    let kind = detect_kind(content_type, &bytes);

    if html_only.unwrap_or(false) && kind != DocKind::Html {
        return Err("Not a web page".to_string());
    }

    match kind {
        DocKind::Html => Ok(FetchedArticle::Html(decode_response_text(&bytes, western))),
        DocKind::Text => Ok(FetchedArticle::Text(decode_response_text(&bytes, western))),
        DocKind::Pdf => Ok(FetchedArticle::Pdf(
            super::pdf::text_from_bytes_async(bytes).await?,
        )),
        DocKind::Image(mime) => Ok(FetchedArticle::Image(image_src(
            response.url(),
            &mime,
            &bytes,
        ))),
        DocKind::Unsupported(mime) => Err(format!("Can't show this file type ({mime}) here")),
    }
}

#[derive(serde::Serialize)]
pub struct ImageData {
    pub mime: String,
    pub data: String,
}

/// Fetches an image and returns it base64-encoded, bypassing CORS so the
/// frontend can draw it to a canvas without tainting it.
#[tauri::command]
pub async fn fetch_image_base64(
    url: String,
    user_agent: Option<String>,
) -> Result<ImageData, String> {
    use base64::Engine as _;

    validate_url(&url)?;

    let client = build_client(user_agent.as_deref(), "image")?;

    let mut response = client
        .get(&url)
        .send()
        .await
        .map_err(|e| map_send_error(e, "image"))?;

    if is_blocked_status(response.status()) {
        return Err(blocked_message("image"));
    }

    if !response.status().is_success() {
        return Err(format!("Server returned HTTP {}", response.status()));
    }

    let mime = response
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("image/jpeg")
        .to_string();

    let bytes = read_capped(&mut response, "Image").await?;

    Ok(ImageData {
        mime,
        data: base64::engine::general_purpose::STANDARD.encode(&bytes),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_chrome_is_recent_enough_for_tollbit_sites() {
        // heise.de/TollBit blocks Chrome/124.0.0.0 exactly; require the UA to
        // carry a Chrome major version at or above the known-good 131.
        let major: u32 = BROWSER_USER_AGENT
            .split("Chrome/")
            .nth(1)
            .and_then(|rest| rest.split('.').next())
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        assert!(
            major >= 131,
            "Chrome major {major} too old; heise.de/TollBit blocks stale versions"
        );
    }

    #[test]
    fn redirect_hop_blocks_private_targets() {
        for url in [
            "http://127.0.0.1/x",
            "http://192.168.0.1/",
            "http://[fd00::1]/",
            "http://localhost/",
            "file:///etc/passwd",
        ] {
            let parsed = Url::parse(url).unwrap();
            assert!(
                check_redirect(&parsed, "article").is_err(),
                "should block hop {url}"
            );
        }
        let ok = Url::parse("https://example.com/article").unwrap();
        assert!(check_redirect(&ok, "article").is_ok());
    }

    #[test]
    fn redirect_hop_blocks_tollbit_hosts_precisely() {
        for blocked in [
            "https://tollbit.heise.de/x",
            "https://tollbit.example.org/",
            "https://foo.tollbit.com/",
            "https://tollbit.com/",
        ] {
            let parsed = Url::parse(blocked).unwrap();
            assert!(
                check_redirect(&parsed, "article").unwrap_err() == blocked_message("article"),
                "should block hop {blocked}"
            );
        }
        // Substring lookalikes are not TollBit hosts.
        for allowed in [
            "https://xtollbit.com/",
            "https://notollbit.org/",
            "https://example.com/tollbit",
        ] {
            let parsed = Url::parse(allowed).unwrap();
            assert!(
                check_redirect(&parsed, "article").is_ok(),
                "should allow {allowed}"
            );
        }
    }

    #[test]
    fn blocked_message_matches_fetch_kind() {
        assert_eq!(
            blocked_message("image"),
            "Site blocked the image fetch (paywall or bot protection)"
        );
        assert_eq!(
            blocked_message("article"),
            "Site blocked the article fetch (paywall or bot protection)"
        );
    }

    #[test]
    fn cp1252_table_matches_the_codec_for_all_32_slots() {
        // Ground truth: Python's cp1252 codec (0x81/0x8D/0x8F/0x90/0x9D/0x9F
        // are undefined there and map to U+FFFD).
        let decoded = decode_response_text(&(0x80u8..=0x9f).collect::<Vec<u8>>(), true);
        assert_eq!(
            decoded,
            "\u{20ac}\u{fffd}\u{201a}\u{0192}\u{201e}\u{2026}\u{2020}\u{2021}\u{02c6}\u{2030}\u{0160}\u{2039}\u{0152}\u{fffd}\u{017d}\u{fffd}\u{fffd}\u{2018}\u{2019}\u{201c}\u{201d}\u{2022}\u{2013}\u{2014}\u{02dc}\u{2122}\u{0161}\u{203a}\u{0153}\u{fffd}\u{017e}\u{0178}"
        );
    }

    #[test]
    fn non_utf8_bodies_use_the_windows1252_heuristic() {
        // 0xFC = "ü" in Latin-1/cp1252; 0x93 = “ (cp1252 curly quote);
        // 0x92 is the common Windows apostrophe.
        assert_eq!(
            decode_response_text(b"M\xfc\x93ler", true),
            "M\u{fc}\u{201c}ler"
        );
        assert_eq!(decode_response_text(b"don\x92t", true), "don\u{2019}t");
        // UTF-8 passes through, charset flag irrelevant.
        assert_eq!(decode_response_text("Müller".as_bytes(), true), "Müller");
    }

    #[test]
    fn utf8_pages_with_a_bad_byte_stay_lossy_utf8() {
        // One corrupt byte must not flip the whole page into cp1252 ("Ã©").
        assert_eq!(decode_response_text(b"Caf\xfe", false), "Caf\u{fffd}");
    }

    #[test]
    fn western_charset_detection_from_content_type() {
        assert!(wants_cp1252_family(Some("text/html; charset=iso-8859-1")));
        assert!(wants_cp1252_family(Some(
            "text/html;charset=\"windows-1252\""
        )));
        assert!(wants_cp1252_family(Some("TEXT/HTML; charset=Latin1")));
        assert!(!wants_cp1252_family(Some("text/html; charset=utf-8")));
        assert!(!wants_cp1252_family(Some("text/html")));
        assert!(!wants_cp1252_family(None));
    }

    #[test]
    fn source_chain_message_prefers_the_cause() {
        #[derive(Debug)]
        struct Inner;
        impl std::fmt::Display for Inner {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "connection reset")
            }
        }
        impl std::error::Error for Inner {}

        #[derive(Debug)]
        struct Outer(Inner);
        impl std::fmt::Display for Outer {
            fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                write!(f, "generic wrapper")
            }
        }
        impl std::error::Error for Outer {
            fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
                Some(&self.0)
            }
        }
        assert_eq!(source_chain_message(&Outer(Inner)), "connection reset");
    }

    /// Runs `f` against a one-shot raw-HTTP server on 127.0.0.1. The clients
    /// built in tests hit it directly (the commands' `validate_url` guard is
    /// not part of these helpers), so no external network is involved.
    fn with_test_server(response: String, f: impl FnOnce(u16) + Send) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                use std::io::{BufRead, Write};
                // Read the request before answering, so the response can't
                // race the client's write (connection reset → flaky tests).
                let mut reader = std::io::BufReader::new(&stream);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line) {
                        Ok(0) | Err(_) => break,
                        Ok(_) if line == "\r\n" || line == "\n" => break,
                        Ok(_) => {}
                    }
                }
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });
        f(port);
    }

    #[test]
    fn send_error_maps_redirect_policy_message_to_user() {
        with_test_server(
            "HTTP/1.1 302 Found\r\nLocation: https://tollbit.heise.de/x\r\nContent-Length: 0\r\n\r\n".to_string(),
            |port| {
                let send = tauri::async_runtime::block_on(async {
                    let client = build_client(None, "article").unwrap();
                    client.get(format!("http://127.0.0.1:{port}/")).send().await
                });
                let err = match send {
                    // Sandboxed CI runners may refuse loopback connections;
                    // nothing to assert about our policy then.
                    Err(e) if e.is_connect() => {
                        eprintln!("skipping redirect test: loopback refused");
                        return;
                    }
                    Err(e) => e,
                    Ok(_) => panic!("expected a redirect error"),
                };
                // The raw error only says "error following redirect"; the
                // mapped message must carry the policy's text.
                let mapped = map_send_error(err, "article");
                assert!(mapped.contains("Site blocked the article fetch"), "{mapped}");
            },
        );
    }

    #[test]
    fn content_length_cap_rule() {
        assert!(content_length_over_cap(Some(MAX_BODY_BYTES as u64 + 1)));
        assert!(!content_length_over_cap(Some(MAX_BODY_BYTES as u64)));
        assert!(!content_length_over_cap(None));
    }

    #[test]
    fn read_capped_rejects_oversized_bodies() {
        with_test_server(
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
                MAX_BODY_BYTES + 1
            ),
            |port| {
                let result = tauri::async_runtime::block_on(async {
                    let client = build_client(None, "image").unwrap();
                    let mut resp =
                        match client.get(format!("http://127.0.0.1:{port}/")).send().await {
                            Ok(resp) => resp,
                            Err(e) if e.is_connect() => return Err(true),
                            Err(_) => return Err(false),
                        };
                    Ok(read_capped(&mut resp, "Image").await)
                });
                match result {
                    Err(true) => eprintln!("skipping size-cap test: loopback refused"),
                    Err(false) => panic!("fetch failed"),
                    Ok(Err(err)) => assert_eq!(err, "Image too large"),
                    Ok(Ok(_)) => panic!("expected size-cap rejection"),
                }
            },
        );
    }

    #[test]
    fn blocked_status_covers_payment_required_only() {
        assert!(is_blocked_status(reqwest::StatusCode::PAYMENT_REQUIRED));
        assert!(!is_blocked_status(reqwest::StatusCode::FORBIDDEN));
        assert!(!is_blocked_status(reqwest::StatusCode::NOT_FOUND));
    }

    const PDF_BYTES: &[u8] = b"%PDF-1.5\n%\xe2\xe3\xcf\xd3\n8 0 obj";

    #[test]
    fn detect_kind_reads_web_pages_as_html() {
        let html = b"<!doctype html><p>hi</p>";
        assert_eq!(
            detect_kind(Some("text/html; charset=utf-8"), html),
            DocKind::Html
        );
        assert_eq!(
            detect_kind(Some("application/xhtml+xml"), html),
            DocKind::Html
        );
        assert_eq!(detect_kind(Some("TEXT/HTML"), html), DocKind::Html);
        assert_eq!(detect_kind(None, html), DocKind::Html);
    }

    #[test]
    fn detect_kind_finds_pdfs_by_type_or_bytes() {
        // The zhangzk.net case: raw PDF bytes were decoded as text.
        assert_eq!(
            detect_kind(Some("application/pdf"), PDF_BYTES),
            DocKind::Pdf
        );
        assert_eq!(
            detect_kind(Some("application/octet-stream"), PDF_BYTES),
            DocKind::Pdf
        );
        assert_eq!(detect_kind(Some("text/html"), PDF_BYTES), DocKind::Pdf);
        assert_eq!(detect_kind(None, PDF_BYTES), DocKind::Pdf);
        let mut junk_first = b"\r\n\r\n".to_vec();
        junk_first.extend_from_slice(PDF_BYTES);
        assert_eq!(detect_kind(None, &junk_first), DocKind::Pdf);
    }

    #[test]
    fn detect_kind_marks_other_binaries_unsupported() {
        assert_eq!(
            detect_kind(Some("application/zip"), b"PK\x03\x04"),
            DocKind::Unsupported("application/zip".into())
        );
        assert_eq!(
            detect_kind(Some("application/octet-stream"), b"\x00\x01\x02"),
            DocKind::Unsupported("application/octet-stream".into())
        );
        assert_eq!(
            detect_kind(Some("video/mp4"), b"\x00\x00\x00\x18ftypmp42"),
            DocKind::Unsupported("video/mp4".into())
        );
    }

    #[test]
    fn detect_kind_finds_images_by_type_or_bytes() {
        let png = b"\x89PNG\r\n\x1a\n\x00\x00";
        let jpeg = b"\xff\xd8\xff\xe0\x00\x10JFIF";
        let gif = b"GIF89a\x01\x00";
        let webp = b"RIFF\x24\x00\x00\x00WEBPVP8 ";
        let image = |m: &str| DocKind::Image(m.into());
        assert_eq!(detect_kind(Some("image/png"), png), image("image/png"));
        // Bytes win over a generic or wrong header, and set the real type.
        assert_eq!(
            detect_kind(Some("application/octet-stream"), jpeg),
            image("image/jpeg")
        );
        assert_eq!(detect_kind(Some("image/png"), gif), image("image/gif"));
        assert_eq!(detect_kind(None, webp), image("image/webp"));
        assert_eq!(detect_kind(Some("image/webp"), b""), image("image/webp"));
    }

    #[test]
    fn detect_kind_refuses_svg() {
        let svg = b"<svg xmlns='http://www.w3.org/2000/svg'><script/></svg>";
        assert_eq!(
            detect_kind(Some("image/svg+xml"), svg),
            DocKind::Unsupported("image/svg+xml".into())
        );
    }

    #[test]
    fn detect_kind_reads_text_files_as_text() {
        assert_eq!(
            detect_kind(Some("text/plain; charset=utf-8"), b"Hello"),
            DocKind::Text
        );
        assert_eq!(
            detect_kind(Some("text/markdown"), b"# Title"),
            DocKind::Text
        );
        assert_eq!(
            detect_kind(Some("application/json"), b"{\"a\":1}"),
            DocKind::Text
        );
        assert_eq!(
            detect_kind(Some("text/javascript"), b"let a = 1;"),
            DocKind::Text
        );
        // A web page mislabelled as text/plain still reads as a page.
        assert_eq!(
            detect_kind(Some("text/plain"), b"<!doctype html><p>hi"),
            DocKind::Html
        );
    }

    #[test]
    fn image_src_links_https_and_inlines_the_rest() {
        let https = Url::parse("https://x.net/a.png").unwrap();
        assert_eq!(
            image_src(&https, "image/png", b"abc"),
            "https://x.net/a.png"
        );
        let http = Url::parse("http://x.net/a.png").unwrap();
        assert_eq!(
            image_src(&http, "image/png", b"abc"),
            "data:image/png;base64,YWJj"
        );
    }

    #[test]
    fn detect_kind_keeps_mislabelled_html_readable() {
        let html = b"\n  <html><body>hi</body></html>";
        assert_eq!(
            detect_kind(Some("application/octet-stream"), html),
            DocKind::Html
        );
    }

    #[test]
    fn fetched_article_serializes_as_kind_and_body() {
        let json = serde_json::to_string(&FetchedArticle::Pdf("text".into())).unwrap();
        assert_eq!(json, r#"{"kind":"pdf","body":"text"}"#);
        let json = serde_json::to_string(&FetchedArticle::Html("<p>".into())).unwrap();
        assert_eq!(json, r#"{"kind":"html","body":"<p>"}"#);
        let json = serde_json::to_string(&FetchedArticle::Text("a".into())).unwrap();
        assert_eq!(json, r#"{"kind":"text","body":"a"}"#);
        let json = serde_json::to_string(&FetchedArticle::Image("u".into())).unwrap();
        assert_eq!(json, r#"{"kind":"image","body":"u"}"#);
    }

    #[test]
    fn resolve_user_agent_prefers_webview_ua_and_falls_back() {
        assert_eq!(
            resolve_user_agent(Some("Mozilla/5.0 (Macintosh...) Safari/605.1.15")),
            "Mozilla/5.0 (Macintosh...) Safari/605.1.15"
        );
        assert_eq!(resolve_user_agent(None), BROWSER_USER_AGENT);
        assert_eq!(resolve_user_agent(Some("")), BROWSER_USER_AGENT);
    }

    #[test]
    fn accepts_plain_http_and_https_urls() {
        assert!(validate_url("https://example.com/article").is_ok());
        assert!(validate_url("http://example.com/a/b?c=1").is_ok());
    }

    #[test]
    fn rejects_non_http_schemes() {
        for url in [
            "file:///etc/passwd",
            "ftp://example.com/x",
            "tauri://localhost",
            "javascript:alert(1)",
        ] {
            assert!(validate_url(url).is_err(), "should reject {url}");
        }
    }

    #[test]
    fn rejects_malformed_urls_and_missing_hosts() {
        assert!(validate_url("not a url").is_err());
        assert!(validate_url("https://").is_err());
    }

    #[test]
    fn rejects_loopback_hostnames_case_insensitively() {
        assert!(validate_url("http://localhost:11434/api").is_err());
        assert!(validate_url("http://LOCALHOST/").is_err());
        assert!(validate_url("http://[::1]/").is_err());
    }

    #[test]
    fn rejects_private_and_link_local_ip_literals() {
        for url in [
            "http://127.0.0.1/",
            "http://10.1.2.3/",
            "http://192.168.1.1/",
            "http://172.16.0.1/",
            "http://172.31.255.255/",
            "http://169.254.1.1/",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[fd00::1]/",
            "http://[fe80::1]/",
            "http://[::]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[::ffff:10.1.2.3]/",
            "http://[::ffff:192.168.1.1]/",
        ] {
            assert!(validate_url(url).is_err(), "should reject {url}");
        }
    }

    #[test]
    fn allows_public_ip_literals_and_public_ranges_that_look_similar() {
        assert!(validate_url("http://8.8.8.8/").is_ok());
        // Just outside the private ranges.
        assert!(validate_url("http://172.15.0.1/").is_ok());
        assert!(validate_url("http://172.32.0.1/").is_ok());
        assert!(validate_url("http://100.1.1.1/").is_ok());
        // An IPv4-mapped literal of a public address is still public.
        assert!(validate_url("http://[::ffff:8.8.8.8]/").is_ok());
    }
}
