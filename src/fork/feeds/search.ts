// SQLite's unicode61 tokenizer ignores case and Latin accents. Keep the original text for display.
const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();
const tokens = (s: string) => s.matchAll(/[\p{L}\p{N}][\p{L}\p{N}\p{M}]*/gu);

export function searchTerms(words: string): string[] {
  return Array.from(tokens(words), (m) => fold(m[0]));
}

export function matches(text: string, terms: string[]): boolean {
  const words = searchTerms(text);
  return terms.every((term, i) => words.some((word) => i === terms.length - 1 ? word.startsWith(term) : word === term));
}

/** Matching spans in the original string, never HTML supplied by the feed. */
export function highlights(text: string, terms: string[]) {
  const runs: { text: string; hit: boolean }[] = [];
  let from = 0;
  for (const token of tokens(text)) {
    const word = fold(token[0]);
    if (!terms.some((term, i) => i === terms.length - 1 ? word.startsWith(term) : word === term)) continue;
    if (token.index > from) runs.push({ text: text.slice(from, token.index), hit: false });
    runs.push({ text: token[0], hit: true });
    from = token.index + token[0].length;
  }
  if (from < text.length) runs.push({ text: text.slice(from), hit: false });
  return runs;
}
