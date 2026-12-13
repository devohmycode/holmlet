// The feed reader's commands and event (Rust: src-tauri/src/fork/feeds). In the browser and the demo, two sample feeds answer from
// memory, paged and filtered as the database does (`page`), so the list can be designed and tried without the app.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isNative } from "../../platform/native";
import { webLink } from "./reader";
import { page, type Article, type Query } from "./list";

export type { Article, Cursor, Query } from "./list";

export interface FullArticle extends Omit<Article, "read" | "preview"> {
  site?: string | null;
  feedTitle?: string | null;
  content: string;
  attachments: { url: string; mime?: string | null; length?: number | null }[];
  images: boolean;
}

export interface Feed {
  id: number;
  address: string;
  title?: string | null;
  site?: string | null;
  icon?: string | null;
  folder?: number | null;
  error?: string | null;
  suspended?: boolean;
  unread: number;
}

export interface Folder {
  id: number;
  name: string;
}

/** What a round of fetches left for one feed. */
export interface Report {
  feed: number;
  added: number;
  changed: number;
  error?: string | null;
}

// ---------- Sample feeds (browser and demo) ----------

const sampleFeeds: Feed[] = [
  { id: 1, address: "https://orbit.example/feed", title: "Orbit", site: "https://orbit.example", folder: 1, unread: 0 },
  { id: 2, address: "https://fieldnotes.example/rss", title: "Field Notes", site: "https://fieldnotes.example", folder: null, unread: 0 },
];
const sampleFolders: Folder[] = [{ id: 1, name: "Science" }];
const subjects: [string, string][] = [
  ["A night at the observatory", "The team opens the dome at dusk for a first look at Saturn’s rings."],
  ["Mapping the dawn chorus", "A walk through the woods with a microphone reveals how birds share the airwaves."],
  ["Photographing the Moon", "A tripod, a short exposure and a clear view of the horizon are enough to get started."],
  ["Where the river bends", "A new footpath follows the old railway line through the valley."],
  ["Comets on the way", "Two comets cross the evening sky this month, one of them bright enough to see without a telescope."],
];
let samples: Article[] | null = null;

function sampleArticles(): Article[] {
  if (samples) return samples;
  const now = Math.floor(Date.now() / 1000);
  samples = Array.from({ length: 240 }, (_, i) => {
    const [title, preview] = subjects[i % subjects.length];
    return { id: 240 - i, feed: (i % 2) + 1, at: now - i * 2700, title: i < subjects.length ? title : `${title} (${Math.floor(i / subjects.length) + 1})`,
      link: `https://${i % 2 ? "fieldnotes" : "orbit"}.example/posts/${240 - i}`, author: "Alex Morgan", preview, read: i > 3, starred: i === 2 };
  });
  return samples;
}

const sampleFolder = (feed: number) => sampleFeeds.find((f) => f.id === feed)?.folder;
const wait = () => new Promise((r) => setTimeout(r, 120));

export const feeds = {
  async list(): Promise<{ feeds: Feed[]; folders: Folder[] }> {
    if (isNative) return invoke("holmlet_feeds_list");
    const all = sampleArticles();
    return { feeds: sampleFeeds.map((f) => ({ ...f, unread: all.filter((a) => a.feed === f.id && !a.read).length })), folders: sampleFolders };
  },
  async articles(query: Query): Promise<Article[]> {
    if (isNative) return invoke("holmlet_feeds_articles", { query });
    await wait();
    return page(sampleArticles(), query, sampleFolder).map((a) => ({ ...a }));
  },
  async article(article: number): Promise<FullArticle> {
    if (isNative) return invoke("holmlet_feeds_article", { article });
    const item = sampleArticles().find((a) => a.id === article);
    if (!item) throw new Error("not-found");
    item.read = true;
    const source = sampleFeeds.find((f) => f.id === item.feed)!;
    return {
      ...item, feedTitle: source.title, site: source.site, images: false,
      content: `<p>${item.preview}</p><img src="${source.site}/photos/${article}.jpg" alt="">
        <p>Explore the <a href="${source.site}/archive">archive</a> for more stories from ${source.title}.</p>`,
      attachments: [{ url: `${source.site}/notes.pdf`, mime: "application/pdf" }],
    };
  },
  async link(url: string): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_link", { url });
    if (webLink(url)) window.open(url, "_blank", "noopener,noreferrer");
  },
  async image(article: number, url: string): Promise<string> {
    return isNative ? invoke("holmlet_feeds_image", { article, url }) : url;
  },
  async mark(articles: number[], read: boolean): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_mark", { articles, read });
    for (const a of sampleArticles()) if (articles.includes(a.id)) a.read = read;
  },
  async star(article: number, starred: boolean): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_star", { article, starred });
    for (const a of sampleArticles()) if (a.id === article) a.starred = starred;
  },
  /** Marks read what the list showed: the feed's, the folder's or every article that arrived by `until` (seconds). */
  async markAll(scope: { feed?: number | null; folder?: number | null }, until: number): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_mark_all", { feed: scope.feed ?? null, folder: scope.folder ?? null, until });
    for (const a of page(sampleArticles(), { ...scope, limit: 500 }, sampleFolder)) if (a.at <= until) a.read = true;
  },
  /** Opens the article's page in the browser, and marks it read. */
  async open(article: number): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_open", { article });
    const item = sampleArticles().find((a) => a.id === article);
    if (item) {
      item.read = true;
      if (item.link) await feeds.link(item.link);
    }
  },
  /** Fetches one feed, or all of them, now. */
  async refresh(feed?: number): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_refresh", { feed: feed ?? null });
  },
  /** Calls `f` after each round of fetches; gives the function that stops listening. */
  onUpdated(f: (reports: Report[]) => void): () => void {
    if (!isNative) return () => {};
    const off = listen<Report[]>("feeds://updated", (e) => f(e.payload));
    return () => void off.then((stop) => stop());
  },
};
