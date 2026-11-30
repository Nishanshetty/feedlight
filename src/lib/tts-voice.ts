// Choosing a voice for read-aloud: the system voice that suits the article,
// and the playback speeds.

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
