import { describe, expect, it } from "vitest";
import { articleParagraphs, tagSpeakableBlocks } from "./tts-text";

describe("articleParagraphs", () => {
  it("reads a list item that wraps a paragraph once", () => {
    expect(articleParagraphs("<ul><li><p>Only once.</p></li></ul>")).toEqual([
      "Only once.",
    ]);
  });

  it("reads a nested list item once, separately from its parent", () => {
    const html =
      "<ul><li>Parent <ul><li>Child</li></ul> tail</li><li>Next</li></ul>";
    expect(articleParagraphs(html)).toEqual(["Parent tail", "Child", "Next"]);
  });

  it("reads quotes, captions, code and table cells that used to be skipped", () => {
    const html =
      "<blockquote>Quoted.</blockquote><figure><figcaption>Caption.</figcaption></figure>" +
      "<pre>code()</pre><table><tr><th>Head</th><td>Cell</td></tr></table>";
    expect(articleParagraphs(html)).toEqual([
      "Quoted.",
      "Caption.",
      "code()",
      "Head",
      "Cell",
    ]);
  });

  it("reads a quote's paragraphs, not the quote around them", () => {
    expect(
      articleParagraphs("<blockquote><p>One.</p><p>Two.</p></blockquote>"),
    ).toEqual(["One.", "Two."]);
  });

  it("keeps inline text together and turns line breaks into spaces", () => {
    expect(
      articleParagraphs("<p>A <em>bold</em> move<br>next line</p>"),
    ).toEqual(["A bold move next line"]);
  });

  it("falls back to the whole text when there are no blocks", () => {
    expect(articleParagraphs("<div>Just   text</div>")).toEqual(["Just text"]);
  });
});

describe("tagSpeakableBlocks", () => {
  it("numbers exactly the blocks that are read, in the same order", () => {
    const html = "<ul><li><p>One</p></li></ul><p></p><p>Two</p>";
    const tagged = new DOMParser().parseFromString(
      tagSpeakableBlocks(html),
      "text/html",
    );
    const numbered = Array.from(
      tagged.querySelectorAll("[data-tts-idx]"),
      (el) => [el.getAttribute("data-tts-idx"), el.textContent],
    );
    expect(numbered).toEqual([
      ["0", "One"],
      ["1", "Two"],
    ]);
    expect(articleParagraphs(html)).toEqual(["One", "Two"]);
  });
});
