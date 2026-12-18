import { describe, expect, it } from "vitest";

import { pdfTextToHtml, pdfTitleFromPath } from "./pdf";

describe("pdfTextToHtml", () => {
  it("splits on blank lines and joins wrapped lines", () => {
    expect(pdfTextToHtml("One line\nwrapped.\n\nSecond para.")).toBe(
      "<p>One line wrapped.</p><p>Second para.</p>",
    );
  });

  it("falls back to one paragraph per line without blank lines", () => {
    expect(pdfTextToHtml("First\nSecond")).toBe("<p>First</p><p>Second</p>");
  });

  it("escapes markup in the text", () => {
    expect(pdfTextToHtml("a < b & c\n\n<script>")).toBe(
      "<p>a &lt; b &amp; c</p><p>&lt;script&gt;</p>",
    );
  });

  it("returns an empty string when there is no text", () => {
    expect(pdfTextToHtml("  \n\n \n")).toBe("");
  });
});

describe("pdfTitleFromPath", () => {
  it("uses the file name without .pdf", () => {
    expect(pdfTitleFromPath("/Users/me/Papers/On Proof.PDF")).toBe("On Proof");
  });
});
