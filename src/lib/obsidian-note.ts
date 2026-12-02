// Builds the parts of an Obsidian note that Feedlight owns: the frontmatter keys
// in OWNED_KEYS and the markdown between the feedlight:start/end markers. The
// `sync_note` Rust command merges them into the file and keeps everything else.

export type NoteInput = {
  itemId: string;
  title: string | null;
  link: string | null;
  feedTitle: string | null;
  author: string | null;
  publishedAt: string | null;
  tags: string[];
  takeaways: string[];
  highlights: Array<{ quote: string; note: string | null }>;
};

/** Frontmatter keys Feedlight writes and may replace on every sync. */
export const OWNED_KEYS = [
  "title",
  "source",
  "feed",
  "author",
  "published",
  "tags",
  "feedlight_id",
];

export function noteTitle(title: string | null): string {
  return title?.trim() || "Untitled";
}

/** A YAML double-quoted scalar. JSON string escapes are valid YAML ones. */
function yamlString(value: string): string {
  return JSON.stringify(value);
}

/** Obsidian tags can't contain spaces or start with "#". */
export function obsidianTag(name: string): string {
  return name.trim().replace(/^#+/, "").replace(/\s+/g, "-");
}

function isoDate(value: string | null): string | null {
  if (!value) return null;
  const d = new Date(value);
  return Number.isNaN(d.getTime()) ? null : d.toISOString().slice(0, 10);
}

export function buildFrontmatter(n: NoteInput): string {
  const lines = [`title: ${yamlString(noteTitle(n.title))}`];
  if (n.link) lines.push(`source: ${yamlString(n.link)}`);
  if (n.feedTitle) lines.push(`feed: ${yamlString(n.feedTitle)}`);
  if (n.author) lines.push(`author: ${yamlString(n.author)}`);
  const published = isoDate(n.publishedAt);
  if (published) lines.push(`published: ${published}`);
  const tags = n.tags.map(obsidianTag).filter(Boolean);
  if (tags.length > 0) {
    lines.push("tags:", ...tags.map((t) => `  - ${yamlString(t)}`));
  }
  lines.push(`feedlight_id: ${yamlString(n.itemId)}`);
  return lines.join("\n");
}

/** Escapes characters that would end a markdown link target early. */
function linkTarget(url: string): string {
  return url.replace(/ /g, "%20").replace(/\(/g, "%28").replace(/\)/g, "%29");
}

function quoteBlock(quote: string): string {
  return `> ${quote.trim().replace(/\s*\n\s*/g, " ")}`;
}

/**
 * The managed markdown: title, source line, takeaways and highlights with
 * their notes. Also used on its own by the "Copy" buttons.
 */
export function buildNoteBody(
  n: Pick<
    NoteInput,
    "title" | "link" | "feedTitle" | "author" | "takeaways" | "highlights"
  >,
): string {
  const lines = [`# ${noteTitle(n.title)}`, ""];
  const by = [n.feedTitle, n.author].filter(Boolean).join(" · ");
  if (n.link) {
    lines.push(`[Source](${linkTarget(n.link)})${by ? ` · ${by}` : ""}`, "");
  } else if (by) {
    lines.push(by, "");
  }
  if (n.takeaways.length > 0) {
    lines.push("## Key takeaways", "");
    for (const t of n.takeaways) lines.push(`- ${t.trim()}`);
    lines.push("");
  }
  if (n.highlights.length > 0) {
    lines.push("## Highlights", "");
    for (const h of n.highlights) {
      lines.push(quoteBlock(h.quote), "");
      const note = h.note?.trim();
      if (note) lines.push(note, "");
    }
  }
  return lines.join("\n").trimEnd() + "\n";
}

/** Opens a note by absolute path in the Obsidian app. */
export function obsidianOpenUrl(path: string): string {
  return `obsidian://open?path=${encodeURIComponent(path)}`;
}
