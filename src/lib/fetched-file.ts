// Turns what `fetch_article_html` returns for a non-web-page link (a PDF, a
// text file, an image) into something the reader can show.

import { escapeHtml, pdfTextToHtml } from "./pdf";

/** What `fetch_article_html` returns. Web pages go through Readability;
 * the other kinds go through `fileToReaderContent`. */
export type FetchedArticle =
  | { kind: "html"; body: string }
  | { kind: "pdf"; body: string } // extracted text
  | { kind: "text"; body: string } // the file as-is
  | { kind: "image"; body: string }; // a URL for <img src>

export type FileContent = {
  title: string;
  siteName: string;
  content: string;
};

/** "https://x.net/docs/TheMathematician.pdf?dl=1" → "TheMathematician". */
export function fileTitleFromUrl(url: string): string {
  try {
    const last = new URL(url).pathname.split("/").filter(Boolean).pop();
    if (last) {
      const name = decodeURIComponent(last).replace(/\.[^.]+$/, "");
      if (name) return name;
    }
  } catch {
    /* fall through */
  }
  return "Document";
}

function escapeAttr(s: string): string {
  return escapeHtml(s).replace(/"/g, "&quot;");
}

/**
 * Reader content for a PDF, text file or image link, or null when there is
 * nothing to show (a PDF without extractable text, an empty file).
 */
export function fileToReaderContent(
  fetched: Exclude<FetchedArticle, { kind: "html" }>,
  url: string,
): FileContent | null {
  const title = fileTitleFromUrl(url);
  switch (fetched.kind) {
    case "pdf": {
      const content = pdfTextToHtml(fetched.body);
      return content ? { title, siteName: "PDF", content } : null;
    }
    case "text":
      return fetched.body.trim()
        ? {
            title,
            siteName: "Text",
            content: `<pre style="white-space: pre-wrap">${escapeHtml(fetched.body)}</pre>`,
          }
        : null;
    case "image":
      return {
        title,
        siteName: "Image",
        content: `<img src="${escapeAttr(fetched.body)}" alt="${escapeAttr(title)}">`,
      };
  }
}
