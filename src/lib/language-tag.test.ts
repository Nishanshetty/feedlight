import { describe, expect, it } from "vitest";
import { normalizeLanguageTag } from "./language-tag";

describe("normalizeLanguageTag", () => {
  it("reduces region and case variants to the primary subtag", () => {
    expect(normalizeLanguageTag("en-US")).toBe("en");
    expect(normalizeLanguageTag("EN")).toBe("en");
    expect(normalizeLanguageTag("en_us")).toBe("en");
    expect(normalizeLanguageTag("  de-AT ")).toBe("de");
    expect(normalizeLanguageTag("eng")).toBe("eng");
  });

  it("rejects anything that is not a bare code", () => {
    expect(normalizeLanguageTag("English")).toBeNull();
    expect(normalizeLanguageTag("e1")).toBeNull();
    expect(normalizeLanguageTag("q")).toBeNull();
    expect(normalizeLanguageTag("")).toBeNull();
    expect(normalizeLanguageTag(null)).toBeNull();
    expect(normalizeLanguageTag(undefined)).toBeNull();
  });
});
