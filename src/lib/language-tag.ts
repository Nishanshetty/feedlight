/**
 * A tag a feed declares (`<language>en-US</language>`) reduced to what
 * `feed_items.language` stores: the primary subtag, lowercased, kept only when
 * it is a bare 2- or 3-letter code. Same rule as Rust's normalize_declared_tag.
 */
export function normalizeLanguageTag(
  tag: string | null | undefined,
): string | null {
  if (!tag) return null;
  const primary = tag.trim().toLowerCase().split(/[-_]/)[0];
  return /^[a-z]{2,3}$/.test(primary) ? primary : null;
}
