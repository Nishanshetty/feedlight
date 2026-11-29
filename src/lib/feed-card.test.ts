import { describe, expect, it } from "vitest";
import { displayAuthor, isYouTubeWatch, progressLabel } from "./feed-card";

describe("displayAuthor", () => {
  it("shows a real name", () => {
    expect(displayAuthor("Fred Wilson", "AVC")).toBe("Fred Wilson");
  });

  it("hides placeholder bylines whatever their case", () => {
    for (const name of ["Author", "AUTHOR", "admin", " Unknown ", "n/a"]) {
      expect(displayAuthor(name, "Some Blog")).toBeNull();
    }
  });

  it("hides an empty or missing author", () => {
    expect(displayAuthor(null, "Blog")).toBeNull();
    expect(displayAuthor("   ", "Blog")).toBeNull();
  });

  it("hides an author that only repeats the feed name", () => {
    expect(displayAuthor("Herman", "herman")).toBeNull();
    expect(displayAuthor("Herman", null)).toBe("Herman");
  });

  it("keeps a name that merely contains a placeholder word", () => {
    expect(displayAuthor("Guest Author Team", "Blog")).toBe(
      "Guest Author Team",
    );
  });
});

describe("isYouTubeWatch", () => {
  it("recognises video links", () => {
    expect(isYouTubeWatch("https://www.youtube.com/watch?v=abc")).toBe(true);
    expect(isYouTubeWatch("https://youtu.be/abc")).toBe(true);
    expect(isYouTubeWatch("https://m.youtube.com/shorts/abc")).toBe(true);
  });

  it("rejects channels, other sites and junk", () => {
    expect(isYouTubeWatch("https://www.youtube.com/@channel")).toBe(false);
    expect(isYouTubeWatch("https://discord.com/blog/black-friday")).toBe(false);
    expect(isYouTubeWatch("not a url")).toBe(false);
  });
});

describe("progressLabel", () => {
  it("labels an article in progress", () => {
    expect(progressLabel(0.4)).toBe("40% read");
    expect(progressLabel(0.1)).toBe("10% read");
  });

  it("says nothing for articles only opened, unstarted or finished", () => {
    expect(progressLabel(0.02)).toBeNull();
    expect(progressLabel(0)).toBeNull();
    expect(progressLabel(0.97)).toBeNull();
    expect(progressLabel(1)).toBeNull();
  });
});
