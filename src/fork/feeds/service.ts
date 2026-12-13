import { isNative } from "../../platform/native";

export interface Feed {
  id: number;
  address: string;
  title?: string | null;
  site?: string | null;
  icon?: string | null;
  folder?: number | null;
  unread: number;
}

export interface Article {
  id: number;
  feed: number;
  title?: string | null;
  author?: string | null;
  published?: number | null;
  updated?: number | null;
  link?: string | null;
  summary?: string | null;
  content?: string | null;
  attachments: { url: string; mime?: string | null; length?: number | null }[];
  read: boolean;
  starred: boolean;
}

const sampleFeeds: Feed[] = [
  { id: 1, address: "https://orbit.example/feed", title: "Orbit", site: "https://orbit.example", unread: 1 },
  { id: 2, address: "https://fieldnotes.example/rss", title: "Field Notes", site: "https://fieldnotes.example", unread: 1 },
];

function sampleArticles(): Article[] {
  const now = Math.floor(Date.now() / 1000);
  return [
    { id: 4, feed: 1, published: now - 900, read: false, starred: false, attachments: [],
      title: "A night at the observatory", summary: "The team opens the dome at dusk for a first look at Saturn’s rings." },
    { id: 3, feed: 2, published: now - 7200, read: false, starred: false, attachments: [],
      title: "Mapping the dawn chorus", summary: "A walk through the woods with a microphone reveals how birds share the airwaves." },
    { id: 2, feed: 1, published: now - 86400, read: true, starred: false, attachments: [],
      title: "Photographing the Moon", summary: "A tripod, a short exposure and a clear view of the horizon are enough to get started." },
    { id: 1, feed: 2, published: now - 172800, read: true, starred: false, attachments: [],
      title: "Where the river bends", summary: "A new footpath follows the old railway line through the valley." },
  ];
}

export const feeds = {
  async list(): Promise<Feed[]> {
    return isNative ? [] : sampleFeeds;
  },
  async articles(): Promise<Article[]> {
    return isNative ? [] : sampleArticles();
  },
};
