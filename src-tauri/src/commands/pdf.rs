/// Extracts plain text from PDF bytes. Shared by local files
/// (`extract_pdf_text`) and PDF links (`extract::fetch_article_html`).
/// Blocking and CPU-heavy: call it from a blocking thread.
pub fn text_from_bytes(bytes: &[u8]) -> Result<String, String> {
    pdf_extract::extract_text_from_mem(bytes).map_err(|e| format!("Could not read PDF: {e}"))
}

/// Runs `text_from_bytes` on a blocking thread to keep the UI responsive on
/// large files. A panic inside the PDF parser surfaces as an error, not a crash.
pub async fn text_from_bytes_async(bytes: Vec<u8>) -> Result<String, String> {
    tokio::task::spawn_blocking(move || text_from_bytes(&bytes))
        .await
        .map_err(|e| format!("Extraction task failed: {e}"))?
}

/// Extracts plain text from a local PDF file so it can be read in the article
/// pane.
#[tauri::command]
pub async fn extract_pdf_text(path: String) -> Result<String, String> {
    let bytes = tokio::fs::read(&path)
        .await
        .map_err(|e| format!("Could not read PDF: {e}"))?;
    text_from_bytes_async(bytes).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_from_bytes_rejects_non_pdf_data() {
        assert!(text_from_bytes(b"<html><body>not a pdf</body></html>").is_err());
    }
}
