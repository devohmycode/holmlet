// The article list's rules that need no page: paging and filtering as the database does, the days the list is split into, and
// the keys that move through it.

/** An article as the list shows it. `at` is its date, or when it was first seen: seconds since 1970. */
export interface Article {
  id: number;
  feed: number;
  title?: string | null;
  author?: string | null;
  at: number;
  link?: string | null;
  preview: string;
  read: boolean;
  starred: boolean;
}

/** Where a page starts: after this article, newest first. */
export interface Cursor {
  at: number;
  id: number;
}

export interface Query {
  words?: string;
  feed?: number | null;
  folder?: number | null;
  unread?: boolean;
  starred?: boolean;
  before?: Cursor | null;
  limit: number;
}

/** One page of `all` for `query`, newest first, as the database pages it. `folderOf` gives each feed's folder. */
export function page(all: Article[], query: Query, folderOf: (feed: number) => number | null | undefined): Article[] {
  const before = query.before;
  return all
    .filter((a) => query.feed == null || a.feed === query.feed)
    .filter((a) => query.folder == null || folderOf(a.feed) === query.folder)
    .filter((a) => !query.unread || !a.read)
    .filter((a) => !query.starred || a.starred)
    .filter((a) => !before || a.at < before.at || (a.at === before.at && a.id < before.id))
    .sort((x, y) => y.at - x.at || y.id - x.id)
    .slice(0, Math.max(1, Math.min(500, query.limit)));
}

/** The cursor after the last article of a page, or null when the page came back short (nothing more to load). */
export function nextCursor(articles: Article[], limit: number): Cursor | null {
  const last = articles[articles.length - 1];
  return last && articles.length >= limit ? { at: last.at, id: last.id } : null;
}

/** The local day of a time, as a number of days, so two times on the same day give the same number. */
export function dayOf(seconds: number, offsetMinutes = new Date(seconds * 1000).getTimezoneOffset()): number {
  return Math.floor((seconds - offsetMinutes * 60) / 86400);
}

/** The list split into days, newest first: each day once, with its articles in order. */
export function byDay(articles: Article[], day: (seconds: number) => number = dayOf): { day: number; articles: Article[] }[] {
  const days: { day: number; articles: Article[] }[] = [];
  for (const a of articles) {
    const d = day(a.at);
    const last = days[days.length - 1];
    if (last && last.day === d) last.articles.push(a);
    else days.push({ day: d, articles: [a] });
  }
  return days;
}

/** Adds the newer articles of a refreshed first page in front of the list, each article once, keeping what was loaded below. */
export function merge(list: Article[], fresh: Article[]): Article[] {
  const known = new Map(list.map((a) => [a.id, a]));
  const added = fresh.filter((a) => !known.has(a.id));
  const updated = new Map(fresh.map((a) => [a.id, a]));
  return [...added, ...list.map((a) => updated.get(a.id) ?? a)].sort((x, y) => y.at - x.at || y.id - x.id);
}

export type Move = "next" | "previous" | "open" | "browser" | "read" | "star";

/** What a key does in the list: j and k (and the arrows) move, Enter reads here, o opens in the browser, m marks read or unread, s stars. */
export function keyMove(key: string): Move | null {
  switch (key) {
    case "j":
    case "ArrowDown":
      return "next";
    case "k":
    case "ArrowUp":
      return "previous";
    case "Enter":
      return "open";
    case "o":
      return "browser";
    case "m":
      return "read";
    case "s":
      return "star";
    default:
      return null;
  }
}
