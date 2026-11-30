// Choosing a voice for read-aloud: the system voice that suits the article,
// the playback speeds, and turning synthesized audio into something playable.

import { invoke } from "@tauri-apps/api/core";

/** The parts of a `SpeechSynthesisVoice` the choice depends on. */
export type VoiceLike = { name: string; lang: string; voiceURI: string };

/** "en-US" → "en". Null for a missing or empty tag. */
export function langBase(tag: string | null | undefined): string | null {
  const base = tag?.trim().toLowerCase().split(/[-_]/)[0];
  return base ? base : null;
}

/** macOS marks its better downloadable voices "(Premium)" and "(Enhanced)". */
export function voiceQuality(name: string): number {
  if (/premium/i.test(name)) return 2;
  if (/enhanced/i.test(name)) return 1;
  return 0;
}

/**
 * The system voice to read an article with. The voice picked in Settings wins
 * when it speaks the article's language (or the language is unknown);
 * otherwise the best installed voice for that language. Null means "leave it
 * to the system default".
 */
export function pickSystemVoice<V extends VoiceLike>(
  voices: V[],
  articleLang: string | null | undefined,
  preferredUri: string | null,
): V | null {
  const preferred = preferredUri
    ? (voices.find((v) => v.voiceURI === preferredUri) ?? null)
    : null;
  const target = langBase(articleLang);
  if (!target) return preferred;
  if (preferred && langBase(preferred.lang) === target) return preferred;

  const matching = voices
    .filter((v) => langBase(v.lang) === target)
    .sort((a, b) => voiceQuality(b.name) - voiceQuality(a.name));
  return matching[0] ?? preferred;
}

/** Playback speeds in the order the speed button cycles through them. */
export const SPEEDS = [1, 1.25, 1.5, 2, 0.75] as const;

export function nextSpeed(current: number): number {
  const i = SPEEDS.indexOf(current as (typeof SPEEDS)[number]);
  return SPEEDS[(i + 1) % SPEEDS.length];
}

/** An installed macOS voice, from the `list_system_voices` command. */
export type SystemVoice = { name: string; lang: string };

let systemVoices: Promise<SystemVoice[]> | null = null;

/**
 * The Mac's installed voices, asked for once per launch. Rejects where
 * there are none to use (another platform); read-aloud then falls back to the
 * webview's own voices.
 */
export function loadSystemVoices(): Promise<SystemVoice[]> {
  systemVoices ??= invoke<SystemVoice[]>("list_system_voices").then((list) => {
    if (list.length === 0) throw new Error("No system voices");
    return list;
  });
  systemVoices.catch(() => {
    systemVoices = null;
  });
  return systemVoices;
}

/** The same voices in the shape `pickSystemVoice` takes (named by name). */
export function asVoiceLike(voices: SystemVoice[]): VoiceLike[] {
  return voices.map((v) => ({ ...v, voiceURI: v.name }));
}

/**
 * MIME type of synthesized audio. Cloud engines return MP3; the system voice
 * returns an .m4a file, which starts with an `ftyp` box at byte 4.
 */
export function audioMimeType(bytes: Uint8Array): string {
  const isMp4 =
    bytes.length > 8 &&
    bytes[4] === 0x66 &&
    bytes[5] === 0x74 &&
    bytes[6] === 0x79 &&
    bytes[7] === 0x70;
  return isMp4 ? "audio/mp4" : "audio/mpeg";
}

/** An object URL for base64 audio, to hand to an `<audio>` element. */
export function audioUrlFromBase64(b64: string): string {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return URL.createObjectURL(new Blob([bytes], { type: audioMimeType(bytes) }));
}
