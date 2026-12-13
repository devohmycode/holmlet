import { useEffect, useState } from "react";
import { locale, t } from "../../i18n";
import { feeds } from "../../platform/services";
import type { Article, Feed } from "./service";

export function FeedsView() {
  const [data, setData] = useState<[Feed[], Article[]] | null>(null);
  useEffect(() => {
    let active = true;
    Promise.all([feeds.list(), feeds.articles()]).then((result) => {
      if (active) setData(result);
    });
    return () => { active = false; };
  }, []);

  if (!data || !data[1].length) {
    return <p className="grid h-full place-items-center text-body text-label-3">{data ? t("Noch keine Artikel.") : t("Wird geladen …")}</p>;
  }

  const [sources, articles] = data;
  const names = new Map(sources.map((feed) => [feed.id, feed.title || feed.site || feed.address]));
  const date = new Intl.DateTimeFormat(locale(), { day: "numeric", month: "short", hour: "numeric", minute: "2-digit" });

  return (
    <ul className="h-full divide-y divide-separator overflow-y-auto px-2">
      {articles.map((article) => {
        const timestamp = article.published ?? article.updated;
        const preview = article.summary || article.content;
        return (
          <li key={article.id} className="flex gap-2 py-2.5">
            <span className="mt-1.5 size-1.5 shrink-0 rounded-full bg-accent" style={{ visibility: article.read ? "hidden" : "visible" }}>
              <span className="sr-only">{t("Ungelesen")}</span>
            </span>
            <div className="min-w-0 flex-1">
              <div className="flex items-center justify-between gap-2 text-caption text-label-3">
                <span className="truncate" dir="auto">{names.get(article.feed)}</span>
                {timestamp != null && <time className="tabular shrink-0">{date.format(timestamp * 1000)}</time>}
              </div>
              <h3 dir="auto" className={`truncate text-body text-label ${article.read ? "font-normal" : "font-bold"}`}>{article.title || t("(Ohne Titel)")}</h3>
              {preview && <p dir="auto" className="line-clamp-2 text-caption text-label-2">{preview}</p>}
            </div>
          </li>
        );
      })}
    </ul>
  );
}
