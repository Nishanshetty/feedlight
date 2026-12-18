// Shared by local PDFs (⌘L → Choose a PDF…) and PDF links opened in the reader.

export function escapeHtml(s: string): string {
  return s.replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
}

/** Turn extracted PDF text into simple paragraph HTML for the reader. */
export function pdfTextToHtml(text: string): string {
  const byBlank = text
    .split(/\n\s*\n/)
    .map((s) => s.replace(/\s+/g, " ").trim())
    .filter(Boolean);
  const paras =
    byBlank.length > 1
      ? byBlank
      : text
          .split(/\n/)
          .map((s) => s.trim())
          .filter(Boolean);
  return paras.map((p) => `<p>${escapeHtml(p)}</p>`).join("");
}

/** "/Users/me/Papers/On Proof.pdf" → "On Proof". */
export function pdfTitleFromPath(path: string): string {
  const base = path.split(/[\\/]/).pop() || "Document";
  return base.replace(/\.pdf$/i, "");
}
