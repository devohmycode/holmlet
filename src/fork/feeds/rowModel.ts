export interface FeedRowOptions {
  latest: boolean;
  folders: number[];
}

export function rowOptions(saved: unknown): FeedRowOptions {
  const value = saved as Partial<FeedRowOptions> | null;
  const ids = Array.isArray(value?.folders) ? value.folders.filter((id) => Number.isSafeInteger(id) && id > 0) : [];
  return { latest: value?.latest === true, folders: [...new Set(ids)] };
}

export function unreadCount(feeds: { folder?: number | null; unread: number }[], folders: number[]): number {
  return feeds.reduce((sum, f) => sum + (!folders.length || (f.folder != null && folders.includes(f.folder)) ? f.unread : 0), 0);
}

export function headlines<T extends { at: number; id: number }>(articles: T[]): T[] {
  return articles.sort((a, b) => b.at - a.at || b.id - a.id).slice(0, 2);
}

export function newest<T extends { at: number; id: number }>(articles: T[]): T | undefined {
  return headlines(articles)[0];
}
