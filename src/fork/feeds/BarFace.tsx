import { useEffect, useState } from "react";
import { openPanel, panel, type PanelAnchor } from "../../features/taskbar/panel";
import type { Body, WidgetContext } from "../../features/taskbar/window/Widget";
import { t } from "../../i18n";
import { settings } from "../../settings/store";
import { Broadcast } from "../../ui/iconset";
import { feeds, type Article } from "./service";
import { headlines, unreadCount } from "./rowModel";
import { barRequest } from "./barRequest";
import { watchFeeds } from "./watch";

async function load(ids: number[]) {
  const sources = await feeds.list();
  const folders = ids.filter((id) => sources.folders.some((folder) => folder.id === id));
  const pages = await Promise.all((folders.length ? folders : [null]).map((folder) => feeds.articles({ folder, limit: 2 })));
  return { count: unreadCount(sources.feeds, folders), articles: headlines(pages.flat()) };
}

function Face({ sample }: { sample: boolean }) {
  const { folders } = settings.use().closed.feedRow;
  const [data, setData] = useState<{ count: number; articles: Article[] }>();
  useEffect(() => {
    if (sample) return;
    return watchFeeds(() => load(folders), setData);
  }, [sample, folders]);
  const count = sample ? 4 : data?.count;
  const articles = sample ? [{ id: 1, title: t("Neuester Artikel"), read: false }] : data?.articles;
  return (
    <span className="flex h-full w-full items-center gap-1.5 text-label">
      <span className="tabular flex h-full shrink-0 items-center gap-1 text-footnote font-semibold hover:text-accent" title={t("Ungelesene Artikel")}>
        <Broadcast size={15} weight="bold" />
        {count == null ? "–" : count}
      </span>
      <span className="flex min-w-0 flex-1 flex-col justify-center border-s border-separator ps-1.5 text-start text-[11px] leading-[14px]">
        {articles?.length ? articles.map((article) => (
          <span key={article.id} data-feed-article={article.id} title={article.title ?? undefined} dir="auto"
            className={`truncate hover:text-accent ${article.read ? "text-label-2" : "font-semibold"}`}>
            {article.title || t("(Ohne Titel)")}
          </span>
        )) : <span className="truncate text-label-2">{t("RSS-Feeds")}</span>}
      </span>
    </span>
  );
}

export function feedsPart(ctx: WidgetContext): Body {
  return { node: <Face sample={!!ctx.sample} />, width: 204 };
}

// The drag handler captures the pointer on the whole button, even for an ordinary click.
export function clickedArticle(e: React.MouseEvent<HTMLButtonElement>): number | null {
  if (!e.detail) return null;
  for (const title of e.currentTarget.querySelectorAll<HTMLElement>("[data-feed-article]")) {
    const r = title.getBoundingClientRect();
    if (e.clientX >= r.left && e.clientX < r.right && e.clientY >= r.top && e.clientY < r.bottom) return Number(title.dataset.feedArticle);
  }
  return null;
}

export function openFeedsPanel(article: number | null, anchor: PanelAnchor) {
  openPanel({ kind: "tool", tool: "feeds" }, anchor);
  barRequest.set({ article });
  // Reopening Flux from the bar's search must not restore a headline from an earlier click.
  if (article !== null) {
    const stop = panel.subscribe(() => {
      stop();
      barRequest.set({ article: null });
    });
  }
}
