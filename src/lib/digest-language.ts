import { invoke } from "@tauri-apps/api/core";

/**
 * The Settings value that means "answer in the language today's articles are
 * in". That decision belongs to Rust: only there are the articles the model is
 * given, and their languages are what "auto" is measured against.
 */
export const DIGEST_LANGUAGE_AUTO = "auto";

/**
 * One language the Digest can be asked for, mirroring `LanguageInfo` in Rust.
 * The list lives in Rust on purpose: a language is offered only where the app
 * can also recognize it in the finished answer, and that check is the Rust one.
 */
export type DigestLanguage = { code: string; name: string };

export function getDigestLanguages(): Promise<DigestLanguage[]> {
  return invoke<DigestLanguage[]>("digest_languages");
}

/** `de-DE` and `pt_BR` both mean `de` and `pt`, the form Rust and Intl want. */
export function languageBase(tag: string | null | undefined): string {
  const [base = ""] = (tag ?? "").trim().toLowerCase().split(/[-_]/);
  return base;
}

/**
 * The name to show: in the app's own language when Intl knows the code, the
 * name Rust reported when it does not, and the code last — so a language saved
 * under a hand-typed or older code still reads as something rather than as a
 * hole.
 */
export function digestLanguageName(
  code: string,
  languages: DigestLanguage[],
): string {
  const base = languageBase(code);
  if (!base) return code;
  const fallback = languages.find((l) => l.code === base)?.name ?? base;
  try {
    return (
      new Intl.DisplayNames(undefined, { type: "language" }).of(base) ??
      fallback
    );
  } catch {
    // Intl refuses a code it cannot parse, which is exactly the case the
    // fallback exists for.
    return fallback;
  }
}

/**
 * What the Digest says when the model answered in another language, after the
 * app already tried once more with the ask placed where a small model weighs it
 * most. Naming both languages is the point: the reader learns which one this
 * model actually answers in instead of wondering why the Digest changed.
 *
 * The names here are the ones Rust reported rather than what Intl localizes them
 * to, because the sentence around them is English: `in Deutsch, not in German`
 * would read as a mistake even though every word in it is right.
 */
export function digestLanguageNote(
  askedCode: string | null,
  answeredCode: string | null,
  languages: DigestLanguage[],
): string | null {
  const asked = askedCode ? nameInSentence(askedCode, languages) : "";
  if (!asked) return null;
  const answered = answeredCode
    ? nameInSentence(answeredCode, languages)
    : "another language";
  return `Your model wrote the highlights in ${answered}, not in ${asked}. Try Auto, or a language this model answers in.`;
}

function nameInSentence(code: string, languages: DigestLanguage[]): string {
  const base = languageBase(code);
  if (!base) return "";
  return (
    languages.find((l) => l.code === base)?.name ??
    digestLanguageName(base, languages)
  );
}
