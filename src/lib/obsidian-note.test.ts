import { describe, expect, it } from "vitest";

import {
  buildFrontmatter,
  buildNoteBody,
  obsidianOpenUrl,
  obsidianTag,
  type NoteInput,
} from "./obsidian-note";

function input(overrides: Partial<NoteInput> = {}): NoteInput {
  return {
    itemId: "item-1",
    title: "How SQLite Scales",
    link: "https://example.com/post",
    feedTitle: "Simon Willison",
    author: "Simon",
    publishedAt: "2026-11-30T09:15:00Z",
    tags: ["databases"],
    takeaways: ["Reads are cheap."],
    highlights: [{ quote: "SQLite handles\n  100k reads", note: "Test this." }],
    ...overrides,
  };
}

describe("buildFrontmatter", () => {
  it("writes every known field", () => {
    expect(buildFrontmatter(input())).toBe(
      [
        'title: "How SQLite Scales"',
        'source: "https://example.com/post"',
        'feed: "Simon Willison"',
        'author: "Simon"',
        "published: 2026-11-30",
        "tags:",
        '  - "databases"',
        'feedlight_id: "item-1"',
      ].join("\n"),
    );
  });

  it("quotes titles that would break YAML", () => {
    const fm = buildFrontmatter(input({ title: 'Rust: "fast"\nand safe' }));
    expect(fm).toContain('title: "Rust: \\"fast\\"\\nand safe"');
  });

  it("skips missing fields and falls back to Untitled", () => {
    const fm = buildFrontmatter(
      input({
        title: "  ",
        link: null,
        feedTitle: null,
        author: null,
        publishedAt: "not a date",
        tags: [],
      }),
    );
    expect(fm).toBe('title: "Untitled"\nfeedlight_id: "item-1"');
  });
});

describe("obsidianTag", () => {
  it("makes tag names valid in Obsidian", () => {
    expect(obsidianTag("#machine learning")).toBe("machine-learning");
    expect(obsidianTag("  ai ")).toBe("ai");
  });
});

describe("buildNoteBody", () => {
  it("includes source, takeaways, highlights and their notes", () => {
    expect(buildNoteBody(input())).toBe(
      [
        "# How SQLite Scales",
        "",
        "[Source](https://example.com/post) · Simon Willison · Simon",
        "",
        "## Key takeaways",
        "",
        "- Reads are cheap.",
        "",
        "## Highlights",
        "",
        "> SQLite handles 100k reads",
        "",
        "Test this.",
        "",
      ].join("\n"),
    );
  });

  it("leaves out empty sections", () => {
    const body = buildNoteBody(
      input({ takeaways: [], highlights: [], feedTitle: null, author: null }),
    );
    expect(body).toBe(
      "# How SQLite Scales\n\n[Source](https://example.com/post)\n",
    );
  });

  it("escapes link targets that contain spaces or parentheses", () => {
    const body = buildNoteBody(input({ link: "https://x.com/a (b)" }));
    expect(body).toContain("[Source](https://x.com/a%20%28b%29)");
  });

  it("skips blank highlight notes", () => {
    const body = buildNoteBody(
      input({ highlights: [{ quote: "q", note: "  " }] }),
    );
    expect(body).toContain("> q\n");
    expect(body.endsWith("> q\n")).toBe(true);
  });
});

describe("obsidianOpenUrl", () => {
  it("encodes the note path", () => {
    expect(obsidianOpenUrl("/Users/me/Vault/A & B.md")).toBe(
      "obsidian://open?path=%2FUsers%2Fme%2FVault%2FA%20%26%20B.md",
    );
  });
});
