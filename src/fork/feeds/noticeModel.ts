export interface Arrival {
  id: number;
  at: number;
  title: string | null;
  linked: boolean;
}

interface Source {
  id: number;
  notices?: boolean;
  title?: string | null;
  site?: string | null;
  address: string;
}

export function keywords(value: string) {
  return [...new Set(value.normalize().toLowerCase().split(/[,،，]/).map((s) => s.trim()).filter(Boolean))];
}

// One card per round. The newest matching article determines the site and the actions.
export function chooseNotice(reports: { feed: number; arrivals?: Arrival[] }[], sources: Source[], words: string[]) {
  const feeds = new Map(sources.map((source) => [source.id, source]));
  let latest: { article: Arrival; source: Source } | undefined;
  let count = 0;
  for (const report of reports) {
    const source = feeds.get(report.feed);
    if (!source) continue;
    for (const article of report.arrivals ?? []) {
      if (!source.notices) {
        const title = article.title?.normalize().toLowerCase();
        if (!title || !words.some((word) => title.includes(word))) continue;
      }
      count++;
      if (!latest || article.at > latest.article.at || (article.at === latest.article.at && article.id > latest.article.id)) {
        latest = { article, source };
      }
    }
  }
  if (!latest) return null;
  const { article, source } = latest;
  let site = source.title;
  if (!site) {
    try { site = new URL(source.site || source.address).hostname; } catch { site = ""; }
  }
  return { article, site, count };
}
