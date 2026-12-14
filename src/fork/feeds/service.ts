// The feed reader's commands and event (Rust: src-tauri/src/fork/feeds). In the browser and the demo, two sample feeds answer from
// memory, paged and filtered as the database does (`page`), so the list can be designed and tried without the app.

import type { Arrival } from "./noticeModel";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { isNative } from "../../platform/native";
import { matches, searchTerms } from "./search";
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
  /** The user's name for it, when renamed (`title` is then that name). */
  name?: string | null;
  /** Minutes between fetches chosen for it; none takes the default. */
  interval?: number | null;
  /** Its remote images are shown without asking. */
  images?: boolean;
  notices?: boolean;
  /** The last fetch that read it, seconds since 1970. */
  fetchedAt?: number | null;
}

export interface Folder {
  id: number;
  name: string;
}

/** A feed found at an address. */
export interface Candidate {
  url: string;
  title?: string | null;
  format: "rss" | "atom" | "json";
}

/** One change to a feed's settings; `resume` puts a feed gone for good back on the schedule. */
export type Edit =
  | { kind: "name"; value: string | null }
  | { kind: "folder"; value: number | null }
  | { kind: "interval"; value: number | null }
  | { kind: "notices"; value: boolean }
  | { kind: "images"; value: boolean }
  | { kind: "resume" };

/** What a round of fetches left for one feed. */
export interface Report {
  arrivals?: Arrival[];
  feed: number;
  added: number;
  changed: number;
  error?: string | null;
}

// ---------- Sample feeds (browser and demo) ----------

const sampleFeeds: Feed[] = [
  { id: 1, address: "https://orbit.example/feed", title: "Orbit", site: "https://orbit.example", folder: 1, unread: 0, fetchedAt: Math.floor(Date.now() / 1000) - 600 },
  { id: 2, address: "https://fieldnotes.example/rss", title: "Field Notes", site: "https://fieldnotes.example", folder: null, unread: 0, interval: 60, fetchedAt: Math.floor(Date.now() / 1000) - 5400 },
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

// A read or a subscription change can come from the bar or the separate settings window.
function changed<T>(value: T): T {
  if (typeof BroadcastChannel === "undefined") return value;
  const channel = new BroadcastChannel("holmlet-feeds-changed");
  channel.postMessage(null);
  channel.close();
  return value;
}

export const feeds = {
  async list(): Promise<{ feeds: Feed[]; folders: Folder[] }> {
    if (isNative) return invoke("holmlet_feeds_list");
    const all = sampleArticles();
    return { feeds: sampleFeeds.map((f) => ({ ...f, unread: all.filter((a) => a.feed === f.id && !a.read).length })), folders: sampleFolders };
  },
  async articles(query: Query): Promise<Article[]> {
    const { words, ...scope } = query;
    if (isNative) return words ? invoke("holmlet_feeds_search", { query: scope, words }) : invoke("holmlet_feeds_articles", { query: scope });
    await wait();
    const terms = searchTerms(words ?? "");
    const all = words ? sampleArticles().filter((a) => matches([a.title, a.author, a.preview, "Explore the archive for more stories"].join(" "), terms)) : sampleArticles();
    return page(all, scope, sampleFolder).map((a) => ({ ...a }));
  },
  async article(article: number): Promise<FullArticle> {
    if (isNative) return invoke<FullArticle>("holmlet_feeds_article", { article }).then(changed);
    const item = sampleArticles().find((a) => a.id === article);
    if (!item) throw new Error("not-found");
    item.read = true;
    changed(null);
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
    if (isNative) return invoke<void>("holmlet_feeds_mark", { articles, read }).then(changed);
    for (const a of sampleArticles()) if (articles.includes(a.id)) a.read = read;
    changed(null);
  },
  async star(article: number, starred: boolean): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_star", { article, starred });
    for (const a of sampleArticles()) if (a.id === article) a.starred = starred;
  },
  /** Marks read what the list showed: the feed's, the folder's or every article that arrived by `until` (seconds). */
  async markAll(scope: { feed?: number | null; folder?: number | null }, until: number): Promise<void> {
    if (isNative) return invoke<void>("holmlet_feeds_mark_all", { feed: scope.feed ?? null, folder: scope.folder ?? null, until }).then(changed);
    for (const a of page(sampleArticles(), { ...scope, limit: 500 }, sampleFolder)) if (a.at <= until) a.read = true;
    changed(null);
  },
  /** Opens the article's page in the browser, and marks it read. */
  async open(article: number): Promise<void> {
    if (isNative) return invoke<void>("holmlet_feeds_open", { article }).then(changed);
    const item = sampleArticles().find((a) => a.id === article);
    if (item) {
      item.read = true;
      if (item.link) await feeds.link(item.link);
      changed(null);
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

  // ---------- Subscriptions (Settings > Feeds) ----------

  /** The feeds at an address. Errors: bad-address, offline, not-found, too-large, failed. */
  async discover(address: string): Promise<Candidate[]> {
    if (isNative) return invoke("holmlet_feeds_discover", { address });
    await wait();
    const host = address.replace(/^https?:\/\//, "").split("/")[0] || "example.com";
    return [{ url: `https://${host}/feed`, title: host, format: "rss" }, { url: `https://${host}/atom.xml`, title: `${host} (Atom)`, format: "atom" }];
  },
  /** Subscribes to a feed and fetches it at once; its id. */
  async subscribe(address: string, folder: number | null): Promise<number> {
    if (isNative) return invoke("holmlet_feeds_subscribe", { address, folder });
    const known = sampleFeeds.find((f) => f.address === address);
    if (known) return known.id;
    const id = Math.max(0, ...sampleFeeds.map((f) => f.id)) + 1;
    sampleFeeds.push({ id, address, title: address.replace(/^https?:\/\//, "").split("/")[0], folder, unread: 0 });
    return id;
  },
  async edit(feed: number, edit: Edit): Promise<void> {
    if (isNative) return invoke<void>("holmlet_feeds_edit", { feed, edit }).then(changed);
    const f = sampleFeeds.find((x) => x.id === feed);
    if (!f) return;
    if (edit.kind === "name") [f.name, f.title] = [edit.value?.trim() || null, edit.value?.trim() || f.address];
    else if (edit.kind === "folder") f.folder = edit.value;
    else if (edit.kind === "interval") f.interval = edit.value;
    else if (edit.kind === "notices") f.notices = edit.value;
    else if (edit.kind === "images") f.images = edit.value;
    else [f.suspended, f.error] = [false, null];
    changed(null);
  },
  /** Unsubscribes: the feed goes with its articles. */
  async remove(feed: number): Promise<void> {
    if (isNative) return invoke<void>("holmlet_feeds_remove", { feed }).then(changed);
    sampleFeeds.splice(sampleFeeds.findIndex((f) => f.id === feed), 1);
    changed(null);
  },
  async addFolder(name: string): Promise<number> {
    if (isNative) return invoke("holmlet_feeds_folder_add", { name });
    const id = Math.max(0, ...sampleFolders.map((d) => d.id)) + 1;
    sampleFolders.push({ id, name: name.trim() });
    return id;
  },
  async renameFolder(folder: number, name: string): Promise<void> {
    if (isNative) return invoke("holmlet_feeds_folder_rename", { folder, name });
    const d = sampleFolders.find((x) => x.id === folder);
    if (d) d.name = name.trim();
  },
  /** Removes a folder; its feeds stay, out of any folder. */
  async removeFolder(folder: number): Promise<void> {
    if (isNative) return invoke<void>("holmlet_feeds_folder_remove", { folder }).then(changed);
    sampleFolders.splice(sampleFolders.findIndex((d) => d.id === folder), 1);
    for (const f of sampleFeeds) if (f.folder === folder) f.folder = null;
    changed(null);
  },
  /** Asks for an OPML file and subscribes to the feeds it lists; how many were added, null when cancelled. Errors: unreadable, too-big, empty. */
  async importOpml(): Promise<number | null> {
    return isNative ? invoke("holmlet_feeds_import") : null;
  },
  /** Writes every subscription to an OPML file in Documents\Holmlet; its path. */
  async exportOpml(): Promise<string> {
    return isNative ? invoke("holmlet_feeds_export") : "Documents/Holmlet/Feeds.opml";
  },
};
