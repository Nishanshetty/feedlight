import { describe, expect, it } from "vitest";
import {
  buildIssueMarkdown,
  defaultIssueTitle,
  isShareable,
  pickSource,
  orderPicks,
  suggestionsSince,
  swapPositions,
  type IssuePick,
} from "./newsletter";

function pick(overrides: Partial<IssuePick>): IssuePick {
  return {
    id: "p",
    issue_id: "i",
    item_id: "item",
    position: 0,
    featured: false,
    comment: "",
    quote: null,
    title: "Title",
    link: "https://example.com/a",
    source: "Example Blog",
    added_at: "2026-12-01T00:00:00Z",
    ...overrides,
  };
}

const issue = { title: "Issue #12 · Dec 5", intro: "" };

describe("defaultIssueTitle", () => {
  it("numbers and dates the issue", () => {
    expect(defaultIssueTitle(12, new Date("2026-12-05T12:00:00Z"))).toBe(
      "Issue #12 · Dec 5",
    );
  });
});

describe("isShareable", () => {
  it("allows feed articles and web pages opened with ⌘L, never local files", () => {
    expect(isShareable(false, "https://a.example/post")).toBe(true);
    expect(isShareable(false, null)).toBe(true);
    expect(isShareable(true, "https://paulgraham.com/earn.html")).toBe(true);
    expect(isShareable(true, "http://example.com/")).toBe(true);
    expect(isShareable(true, "/Users/me/Downloads/statement.pdf")).toBe(false);
    expect(isShareable(true, "file:///Users/me/a.pdf")).toBe(false);
    expect(isShareable(true, null)).toBe(false);
  });
});

describe("pickSource", () => {
  it("names feed articles by their feed and ⌘L pages by their site", () => {
    expect(pickSource(false, "Alpha Blog", "https://a.example/1")).toBe(
      "Alpha Blog",
    );
    expect(
      pickSource(true, "Saved", "https://www.paulgraham.com/earn.html"),
    ).toBe("paulgraham.com");
    expect(pickSource(true, "Saved", "not a url")).toBeNull();
    expect(pickSource(true, "Saved", null)).toBeNull();
  });
});

describe("suggestionsSince", () => {
  it("starts at the last published issue", () => {
    expect(
      suggestionsSince(
        "2026-11-28T18:00:00Z",
        new Date("2026-12-05T00:00:00Z"),
      ),
    ).toBe("2026-11-28T18:00:00Z");
  });

  it("looks back 7 days before the first issue", () => {
    expect(suggestionsSince(null, new Date("2026-12-05T09:00:00Z"))).toBe(
      "2026-11-28T09:00:00Z",
    );
  });
});

describe("orderPicks", () => {
  it("separates the featured pick and keeps the user's order", () => {
    const a = pick({ id: "a", position: 2 });
    const b = pick({ id: "b", position: 0 });
    const c = pick({ id: "c", position: 1, featured: true });
    const { featured, rest } = orderPicks([a, b, c]);
    expect(featured?.id).toBe("c");
    expect(rest.map((p) => p.id)).toEqual(["b", "a"]);
  });

  it("has no featured pick unless one is marked", () => {
    expect(orderPicks([pick({ id: "a" })]).featured).toBeNull();
  });
});

describe("swapPositions", () => {
  const picks = [
    pick({ id: "a", position: 0 }),
    pick({ id: "b", position: 5 }),
    pick({ id: "c", position: 9 }),
  ];

  it("swaps with the neighbour, renumbering from the order", () => {
    expect(swapPositions(picks, "b", -1)).toEqual([
      { id: "b", position: 0 },
      { id: "a", position: 1 },
    ]);
    expect(swapPositions(picks, "b", 1)).toEqual([
      { id: "b", position: 2 },
      { id: "c", position: 1 },
    ]);
  });

  it("can't move past either end or a missing pick", () => {
    expect(swapPositions(picks, "a", -1)).toBeNull();
    expect(swapPositions(picks, "c", 1)).toBeNull();
    expect(swapPositions(picks, "nope", 1)).toBeNull();
  });
});

describe("buildIssueMarkdown", () => {
  const featured = pick({
    id: "f",
    position: 1,
    featured: true,
    title: "Postgres indexing tips",
    link: "https://a.example/postgres",
    source: "Alpha Blog",
    comment: "The clearest explanation of\nindexes I've read.",
    quote: "Use B-tree by default.\nGIN for arrays.",
  });
  const other = pick({
    id: "o",
    position: 0,
    title: "Rust 2.0 released",
    link: "https://b.example/rust",
    source: "Beta News",
    comment: "Big if you write Rust.",
  });

  it("lays out the issue", () => {
    expect(
      buildIssueMarkdown(
        { title: "Issue #12 · Dec 5", intro: "  A good week.  " },
        [other, featured],
        { footer: true },
      ),
    ).toBe(
      [
        "# Issue #12 · Dec 5",
        "A good week.",
        "## ★ Featured",
        "### [Postgres indexing tips](https://a.example/postgres) · Alpha Blog",
        "The clearest explanation of indexes I've read.",
        "> Use B-tree by default.\n> GIN for arrays.",
        "## More worth reading",
        "### [Rust 2.0 released](https://b.example/rust) · Beta News",
        "Big if you write Rust.",
        "---\n\nMade with [Feedlight](https://feedlight.app)",
      ].join("\n\n") + "\n",
    );
  });

  it("uses a single section when nothing is featured", () => {
    const md = buildIssueMarkdown(issue, [other], { footer: false });
    expect(md).toContain("## This week's picks");
    expect(md).not.toContain("Featured");
    expect(md).not.toContain("Feedlight");
  });

  it("skips empty comments and quotes", () => {
    const bare = pick({ comment: "  ", quote: " " });
    expect(buildIssueMarkdown(issue, [bare], { footer: false })).toBe(
      "# Issue #12 · Dec 5\n\n## This week's picks\n\n### [Title](https://example.com/a) · Example Blog\n",
    );
  });

  it("is empty without picks", () => {
    expect(buildIssueMarkdown(issue, [], { footer: true })).toBe("");
  });

  it("escapes brackets and only links web addresses", () => {
    const tricky = pick({
      title: "Arrays [and] slices",
      link: "/Users/me/file.pdf",
      source: null,
    });
    const md = buildIssueMarkdown(issue, [tricky], { footer: false });
    expect(md).toContain("### Arrays [and] slices\n");
    const linked = buildIssueMarkdown(
      issue,
      [pick({ title: "Arrays [and] slices" })],
      { footer: false },
    );
    expect(linked).toContain(
      "[Arrays \\[and\\] slices](https://example.com/a)",
    );
  });

  it("escapes backslashes so a title can't break its own link", () => {
    const md = buildIssueMarkdown(
      issue,
      [pick({ title: "Paths like C:\\Users\\" })],
      { footer: false },
    );
    expect(md).toContain(
      "### [Paths like C:\\\\Users\\\\](https://example.com/a)",
    );
  });

  it("falls back when the title or issue title is empty", () => {
    const md = buildIssueMarkdown(
      { title: " ", intro: "" },
      [pick({ title: null })],
      {
        footer: false,
      },
    );
    expect(md).toContain("# This week's reading");
    expect(md).toContain("### [Untitled]");
  });
});
