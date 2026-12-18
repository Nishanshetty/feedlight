import { describe, expect, it } from "vitest";

import { fileTitleFromUrl, fileToReaderContent } from "./fetched-file";

describe("fileTitleFromUrl", () => {
  it("uses the last path segment without its extension", () => {
    expect(
      fileTitleFromUrl(
        "https://www.zhangzk.net/docs/quotation/TheMathematician.pdf",
      ),
    ).toBe("TheMathematician");
    expect(fileTitleFromUrl("https://x.net/notes/README.md")).toBe("README");
  });

  it("ignores the query and decodes the name", () => {
    expect(fileTitleFromUrl("https://x.net/a/On%20Proof.pdf?dl=1")).toBe(
      "On Proof",
    );
  });

  it("falls back for URLs without a usable name", () => {
    expect(fileTitleFromUrl("https://x.net/")).toBe("Document");
    expect(fileTitleFromUrl("https://x.net/.pdf")).toBe("Document");
    expect(fileTitleFromUrl("https://x.net/%E0%A4%A")).toBe("Document");
    expect(fileTitleFromUrl("not a url")).toBe("Document");
  });
});

describe("fileToReaderContent", () => {
  const url = "https://x.net/files/report.pdf";

  it("renders PDF text as paragraphs", () => {
    expect(
      fileToReaderContent({ kind: "pdf", body: "Hi\n\nThere" }, url),
    ).toEqual({
      title: "report",
      siteName: "PDF",
      content: "<p>Hi</p><p>There</p>",
    });
  });

  it("returns null for a PDF without text", () => {
    expect(fileToReaderContent({ kind: "pdf", body: " \n " }, url)).toBeNull();
  });

  it("renders text files as escaped, wrapping preformatted text", () => {
    const out = fileToReaderContent(
      { kind: "text", body: "a <b>\n  indented" },
      "https://x.net/notes.txt",
    );
    expect(out).toEqual({
      title: "notes",
      siteName: "Text",
      content:
        '<pre style="white-space: pre-wrap">a &lt;b&gt;\n  indented</pre>',
    });
  });

  it("returns null for an empty text file", () => {
    expect(fileToReaderContent({ kind: "text", body: "\n" }, url)).toBeNull();
  });

  it("renders images with escaped attributes", () => {
    const out = fileToReaderContent(
      { kind: "image", body: 'https://x.net/a"b.png' },
      'https://x.net/"quote".png',
    );
    expect(out?.siteName).toBe("Image");
    expect(out?.content).toBe(
      '<img src="https://x.net/a&quot;b.png" alt="&quot;quote&quot;">',
    );
  });
});
