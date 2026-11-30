// Turning an article into the blocks read aloud, one at a time. The same list
// drives the paragraph highlight (`data-tts-idx`), so reading and highlighting
// can never drift apart.

/** Elements that each make one spoken block. */
const BLOCK_SELECTOR =
  "p, h1, h2, h3, h4, h5, h6, li, blockquote, figcaption, pre, td, th, dt, dd";

/**
 * An element's own text: everything inside it except what belongs to a nested
 * block, which is read as its own block. Without this, `<li><p>x</p></li>`
 * or a nested list was read twice.
 */
function ownText(el: Element): string {
  let text = "";
  const walk = (node: Node) => {
    for (const child of Array.from(node.childNodes)) {
      if (child.nodeType === Node.TEXT_NODE) {
        text += child.textContent ?? "";
      } else if (child.nodeType === Node.ELEMENT_NODE) {
        const e = child as Element;
        if (e.matches(BLOCK_SELECTOR)) continue;
        if (e.tagName === "BR") text += " ";
        else walk(e);
      }
    }
  };
  walk(el);
  return text.replace(/\s+/g, " ").trim();
}

export type SpeakableBlock = { el: Element; text: string };

/** The blocks of a parsed article, in reading order, empty ones left out. */
export function speakableBlocks(root: ParentNode): SpeakableBlock[] {
  const blocks: SpeakableBlock[] = [];
  root.querySelectorAll(BLOCK_SELECTOR).forEach((el) => {
    const text = ownText(el);
    if (text) blocks.push({ el, text });
  });
  return blocks;
}

/** The article's text, one string per block. */
export function articleParagraphs(html: string): string[] {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const paragraphs = speakableBlocks(doc.body).map((b) => b.text);
  if (paragraphs.length === 0) {
    const fallback = doc.body.textContent?.replace(/\s+/g, " ").trim();
    if (fallback) paragraphs.push(fallback);
  }
  return paragraphs;
}

/** The article's HTML with each block numbered for the reading highlight. */
export function tagSpeakableBlocks(html: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  speakableBlocks(doc.body).forEach((b, i) =>
    b.el.setAttribute("data-tts-idx", String(i)),
  );
  return doc.body.innerHTML;
}
