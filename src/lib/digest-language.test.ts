import { describe, expect, it } from "vitest";
import {
  digestLanguageName,
  digestLanguageNote,
  languageBase,
  type DigestLanguage,
} from "./digest-language";

// What Rust's `digest_languages` answers, trimmed to a few entries. The names
// here are the English ones Rust reports; the assertions stay open about what
// the app's own locale turns them into.
const languages: DigestLanguage[] = [
  { code: "de", name: "German" },
  { code: "en", name: "English" },
  { code: "zh", name: "Chinese" },
];

describe("languageBase", () => {
  it("drops the region and the case", () => {
    expect(languageBase("de-AT")).toBe("de");
    expect(languageBase("pt_BR")).toBe("pt");
    expect(languageBase("EN")).toBe("en");
  });

  it("answers empty for nothing usable", () => {
    expect(languageBase(null)).toBe("");
    expect(languageBase(undefined)).toBe("");
    expect(languageBase("   ")).toBe("");
  });
});

describe("digestLanguageName", () => {
  it("names a language the app offers, in the app's own language", () => {
    const name = digestLanguageName("de", languages);
    expect(name).not.toBe("de");
    expect(name.length).toBeGreaterThan(1);
  });

  it("keeps a code the list does not hold readable", () => {
    expect(digestLanguageName("qq", languages)).toBe("qq");
  });

  it("reads a regional tag as the language it belongs to", () => {
    expect(digestLanguageName("de-AT", languages)).toBe(
      digestLanguageName("de", languages),
    );
  });

  it("answers nothing usable for an empty code", () => {
    expect(digestLanguageName("", languages)).toBe("");
  });
});

describe("digestLanguageNote", () => {
  it("says nothing when the app asked for no language", () => {
    expect(digestLanguageNote(null, "en", languages)).toBeNull();
  });

  it("names both the asked-for and the answered language", () => {
    const note = digestLanguageNote("de", "en", languages);
    expect(note).toContain("German");
    expect(note).toContain("English");
  });

  it("still reads when the answer was too short to recognize", () => {
    expect(digestLanguageNote("de", null, languages)).toContain(
      "another language",
    );
  });

  it("names a code the list does not hold instead of leaving a hole", () => {
    const note = digestLanguageNote("de", "sv", languages);
    expect(note).toContain("German");
    expect(note).toContain(digestLanguageName("sv", languages));
  });
});
