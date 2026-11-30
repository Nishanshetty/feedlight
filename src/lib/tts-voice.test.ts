import { describe, expect, it } from "vitest";
import {
  audioMimeType,
  langBase,
  nextSpeed,
  pickSystemVoice,
  voiceQuality,
} from "./tts-voice";

const v = (name: string, lang: string) => ({ name, lang, voiceURI: name });

const voices = [
  v("Samantha", "en-US"),
  v("Ava (Premium)", "en-US"),
  v("Anna", "de-DE"),
  v("Anna (Enhanced)", "de-DE"),
  v("Thomas", "fr-FR"),
];

describe("langBase", () => {
  it("takes the language part of a tag", () => {
    expect(langBase("en-US")).toBe("en");
    expect(langBase("pt_BR")).toBe("pt");
    expect(langBase("DE")).toBe("de");
    expect(langBase("")).toBeNull();
    expect(langBase(null)).toBeNull();
  });
});

describe("voiceQuality", () => {
  it("ranks premium above enhanced above the rest", () => {
    expect(voiceQuality("Ava (Premium)")).toBe(2);
    expect(voiceQuality("Anna (Enhanced)")).toBe(1);
    expect(voiceQuality("Samantha")).toBe(0);
  });
});

describe("pickSystemVoice", () => {
  it("uses the chosen voice when it speaks the article's language", () => {
    expect(pickSystemVoice(voices, "en-GB", "Samantha")?.name).toBe("Samantha");
  });

  it("uses the chosen voice when the article's language is unknown", () => {
    expect(pickSystemVoice(voices, null, "Samantha")?.name).toBe("Samantha");
  });

  it("switches to the best voice for another language", () => {
    expect(pickSystemVoice(voices, "de", "Samantha")?.name).toBe(
      "Anna (Enhanced)",
    );
  });

  it("prefers premium voices when nothing is chosen", () => {
    expect(pickSystemVoice(voices, "en", null)?.name).toBe("Ava (Premium)");
  });

  it("keeps the chosen voice when no voice speaks the article's language", () => {
    expect(pickSystemVoice(voices, "ja", "Samantha")?.name).toBe("Samantha");
    expect(pickSystemVoice(voices, "ja", null)).toBeNull();
  });

  it("ignores a chosen voice that is no longer installed", () => {
    expect(pickSystemVoice(voices, null, "Gone")).toBeNull();
  });
});

describe("nextSpeed", () => {
  it("cycles up to 2x, then to 0.75x, then back to 1x", () => {
    expect(nextSpeed(1)).toBe(1.25);
    expect(nextSpeed(2)).toBe(0.75);
    expect(nextSpeed(0.75)).toBe(1);
  });

  it("starts the cycle again from an unknown saved speed", () => {
    expect(nextSpeed(3)).toBe(1);
  });
});

describe("audioMimeType", () => {
  it("recognises the system voice's .m4a audio", () => {
    const m4a = new Uint8Array([0, 0, 0, 28, 0x66, 0x74, 0x79, 0x70, 0x4d]);
    expect(audioMimeType(m4a)).toBe("audio/mp4");
  });

  it("treats everything else as MP3", () => {
    expect(
      audioMimeType(new Uint8Array([0x49, 0x44, 0x33, 4, 0, 0, 0, 0, 0])),
    ).toBe("audio/mpeg");
    expect(audioMimeType(new Uint8Array([]))).toBe("audio/mpeg");
  });
});
