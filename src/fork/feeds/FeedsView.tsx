import { useCallback, useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import { locale, t } from "../../i18n";
import { feeds } from "../../platform/services";
import { Segmented, Select } from "../../ui/controls";
import { ArrowClockwise, ArrowSquareOut, Check, Checks, Star } from "../../ui/iconset";
import { byDay, dayOf, keyMove, merge, nextCursor, type Article, type Cursor, type Query } from "./list";
import { highlights, searchTerms } from "./search";
import { barRequest } from "./barRequest";
import { ArticleReader } from "./ArticleReader";
import type { Feed, Folder, FullArticle } from "./service";

const PAGE = 60;
type Filter = "all" | "unread" | "starred";

/** The scope picked above the list: "all", "folder:<id>" or "feed:<id>". */
function scopeOf(value: string): { feed: number | null; folder: number | null } {
  const [kind, id] = value.split(":");
  return { feed: kind === "feed" ? Number(id) : null, folder: kind === "folder" ? Number(id) : null };
}

const now = () => Math.floor(Date.now() / 1000);

export function FeedsView() {
  const [sources, setSources] = useState<{ feeds: Feed[]; folders: Folder[] } | null>(null);
  const [scope, setScope] = useState("all");
  const [filter, setFilter] = useState<Filter>("all");
  const [articles, setArticles] = useState<Article[] | null>(null);
  const [cursor, setCursor] = useState<Cursor | null>(null);
  const [loadedAt, setLoadedAt] = useState(now);
  const [selected, setSelected] = useState(-1);
  const request = barRequest.use();
  const [reading, setReading] = useState(request.article);
  useEffect(() => setReading(request.article), [request]);
  const [fresh, setFresh] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const loading = useRef(false);
  const generation = useRef(0);
  const input = useRef<HTMLInputElement>(null);
  const [search, setSearch] = useState("");
  const words = search.trim();
  const terms = useMemo(() => searchTerms(words), [words]);
  const highlight = (text: string) => !terms.length ? text : highlights(text, terms).map((r, i) =>
    r.hit ? <mark key={i} className="rounded-sm bg-yellow/30 text-inherit">{r.text}</mark> : r.text);

  useEffect(() => {
    if (reading !== null) return;
    const key = (e: globalThis.KeyboardEvent) => {
      if (!input.current?.getClientRects().length || e.isComposing || e.ctrlKey || e.altKey || e.metaKey) return;
      if (e.key === "/" && !(e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement)) {
        e.preventDefault();
        input.current.select();
      } else if (e.key === "Escape" && search) {
        e.preventDefault();
        e.stopPropagation();
        setSearch("");
        listRef.current?.focus();
      }
    };
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, [reading, search]);

  const query = useMemo((): Query => ({ ...scopeOf(scope), unread: filter === "unread", starred: filter === "starred", limit: PAGE, words }), [scope, filter, words]);

  const loadSources = useCallback(() => void feeds.list().then(setSources), []);

  const onRead = useCallback((item: FullArticle) => {
    setArticles((list) => list?.map((a) => a.id === item.id ? { ...a, read: true, starred: item.starred } : a) ?? null);
    loadSources();
  }, [loadSources]);
  const back = useCallback(() => {
    setReading(null);
    requestAnimationFrame(() => listRef.current?.focus({ preventScroll: true }));
  }, []);

  const reload = useCallback(() => {
    const request = ++generation.current;
    loading.current = true;
    feeds.articles(query).then((page) => {
      if (request !== generation.current) return;
      setArticles(page);
      setCursor(nextCursor(page, PAGE));
      setLoadedAt(now());
      setSelected(-1);
      setFresh(0);
      listRef.current?.scrollTo({ top: 0 });
    }).finally(() => { if (request === generation.current) loading.current = false; });
  }, [query]);

  useEffect(loadSources, [loadSources]);
  useEffect(() => {
    reload();
    return () => { generation.current++; };
  }, [reload]);

  // New articles: added in front when the list is at its top, else counted on a pill, so the reading position stays.
  useEffect(() => feeds.onUpdated((reports) => {
    loadSources();
    const added = reports.reduce((n, r) => n + r.added, 0);
    if (!added) return;
    if (reading === null && (listRef.current?.scrollTop ?? 0) < 40) {
      const request = generation.current;
      feeds.articles(query).then((page) => {
        if (request !== generation.current) return;
        setArticles((list) => (list ? merge(list, page) : page));
        setLoadedAt(now());
      });
    } else setFresh((n) => n + added);
  }), [loadSources, query, reading]);

  // The next page, once the end of the list is less than 400 px away.
  const more = () => {
    const list = listRef.current;
    if (!list || !cursor || loading.current || list.scrollHeight - list.scrollTop - list.clientHeight > 400) return;
    loading.current = true;
    const request = generation.current;
    feeds.articles({ ...query, before: cursor }).then((page) => {
      if (request !== generation.current) return;
      setArticles((items) => [...(items ?? []), ...page]);
      setCursor(nextCursor(page, PAGE));
    }).finally(() => { if (request === generation.current) loading.current = false; });
  };

  const names = useMemo(() => new Map((sources?.feeds ?? []).map((f) => [f.id, f.title || f.site || f.address])), [sources]);
  const update = (id: number, change: Partial<Article>) => setArticles((list) => list?.map((a) => (a.id === id ? { ...a, ...change } : a)) ?? null);

  const toggleRead = (a: Article) => {
    update(a.id, { read: !a.read });
    void feeds.mark([a.id], !a.read).then(loadSources);
  };
  const toggleStar = (a: Article) => {
    update(a.id, { starred: !a.starred });
    void feeds.star(a.id, !a.starred);
  };
  const open = (a: Article) => {
    update(a.id, { read: true });
    void feeds.open(a.id).then(loadSources);
  };
  const markAll = () => {
    setArticles((list) => list?.map((a) => ({ ...a, read: true })) ?? null);
    void feeds.markAll(scopeOf(scope), loadedAt).then(loadSources);
  };

  const onKey = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget) return;
    const move = keyMove(e.key);
    if (!move || !articles?.length || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    if (move === "next" || move === "previous") {
      const next = Math.max(0, Math.min(articles.length - 1, selected + (move === "next" ? 1 : -1)));
      setSelected(next);
      listRef.current?.querySelector(`[data-index="${next}"]`)?.scrollIntoView({ block: "nearest" });
      return;
    }
    const a = articles[selected];
    if (!a) return;
    if (move === "open") setReading(a.id);
    else if (move === "browser") open(a);
    else if (move === "read") toggleRead(a);
    else toggleStar(a);
  };

  const scopes = [
    { value: "all", label: t("Alle Feeds") },
    ...(sources?.folders ?? []).map((d) => ({ value: `folder:${d.id}`, label: d.name })),
    ...(sources?.feeds ?? []).map((f) => ({ value: `feed:${f.id}`, label: `${names.get(f.id)}${f.unread ? ` · ${f.unread}` : ""}` })),
  ];
  const time = new Intl.DateTimeFormat(locale(), { hour: "numeric", minute: "2-digit" });
  const longDay = new Intl.DateTimeFormat(locale(), { weekday: "long", day: "numeric", month: "long" });
  const today = dayOf(now());
  const dayName = (day: number, at: number) => (day === today ? t("Heute") : day === today - 1 ? t("Gestern") : longDay.format(at * 1000));

  let index = -1;
  const list = (
    <div inert={reading !== null} className={`flex h-full flex-col ${reading !== null ? "invisible" : ""}`}>
      <div className="flex shrink-0 items-center gap-2 px-2 pb-1.5">
        <Select value={scope} options={scopes} onChange={setScope} width="11rem" />
        <Segmented id="feeds-filter" size="sm" label={t("Anzeigen")} value={filter} onChange={setFilter}
          options={[{ value: "all", label: t("Alle") }, { value: "unread", label: t("Ungelesen") }, { value: "starred", label: t("Mit Stern") }]} />
        <span className="flex-1" />
        <button type="button" disabled={!!words} className="rounded-full p-1 text-label-2 hover:bg-fill-1 disabled:opacity-40" title={t("Alle als gelesen markieren")} aria-label={t("Alle als gelesen markieren")} onClick={markAll}>
          <Checks size={15} />
        </button>
        <button type="button" className="rounded-full p-1 text-label-2 hover:bg-fill-1" title={t("Aktualisieren")} aria-label={t("Aktualisieren")} onClick={() => void feeds.refresh()}>
          <ArrowClockwise size={15} />
        </button>
      </div>
      <input ref={input} type="search" value={search} onChange={(e) => setSearch(e.target.value)}
        placeholder={t("Artikel durchsuchen") + "  /"} aria-label={t("Artikel durchsuchen")}
        className="mx-2 mb-1 shrink-0 rounded-lg bg-fill-1 px-3 py-1 text-body text-label placeholder:text-label-3 focus:outline-accent" />
      <div ref={listRef} tabIndex={0} onKeyDown={onKey} onScroll={more} className="relative min-h-0 flex-1 overflow-y-auto px-2 outline-none">
        {fresh > 0 && (
          <button type="button" onClick={reload} className="sticky top-1 z-10 mx-auto block rounded-full bg-primary px-3 py-1 text-caption text-on-primary shadow">
            {t("{n} neue Artikel", { n: fresh })}
          </button>
        )}
        {!articles ? (
          <p className="grid h-full place-items-center text-body text-label-3">{t("Wird geladen …")}</p>
        ) : !articles.length ? (
          <p className="grid h-full place-items-center text-body text-label-3">{words ? t("Keine Treffer") : filter === "unread" ? t("Nichts Ungelesenes.") : t("Noch keine Artikel.")}</p>
        ) : (
          byDay(articles).map(({ day, articles: items }) => (
            <section key={day}>
              <h2 className="sticky top-0 z-[1] bg-notch/90 py-1 text-caption font-semibold text-label-3 backdrop-blur">{dayName(day, items[0].at)}</h2>
              <ul className="divide-y divide-separator">
                {items.map((a) => {
                  index += 1;
                  const i = index;
                  const name = names.get(a.feed) ?? "";
                  return (
                    <li key={a.id} data-index={i} onClick={() => { setSelected(i); setReading(a.id); }}
                      className={`group flex cursor-pointer gap-2 rounded-md hover:bg-fill-1 px-1 py-2 ${i === selected ? "bg-fill-1" : ""}`}
                      style={{ contentVisibility: "auto", containIntrinsicSize: "auto 60px" }}>
                      <span aria-hidden className="mt-0.5 grid size-5 shrink-0 place-items-center rounded-md text-[11px] font-bold text-white"
                        style={{ background: `hsl(${(a.feed * 67) % 360} 55% 45%)` }}>
                        {name.trim().charAt(0).toUpperCase() || "·"}
                      </span>
                      <div className="min-w-0 flex-1">
                        <div className="flex items-center justify-between gap-2 text-caption text-label-3">
                          <span className="truncate" dir="auto">{name}{a.author && <> · {highlight(a.author)}</>}</span>
                          <time className="tabular shrink-0">{time.format(a.at * 1000)}</time>
                        </div>
                        <h3 dir="auto" className={`truncate text-body text-label ${a.read ? "font-normal" : "font-bold"}`}>
                          {!a.read && <span className="sr-only">{t("Ungelesen")} · </span>}
                          {a.title ? highlight(a.title) : t("(Ohne Titel)")}
                        </h3>
                        {a.preview && <p dir="auto" className="line-clamp-2 text-caption text-label-2">{highlight(a.preview)}</p>}
                      </div>
                      <div onClick={(e) => e.stopPropagation()} className={`flex shrink-0 flex-col gap-0.5 ${a.starred ? "" : "opacity-0 group-hover:opacity-100 group-focus-within:opacity-100"}`}>
                        <button type="button" className="rounded p-0.5 text-label-2 hover:bg-fill-1" onClick={() => toggleStar(a)}
                          title={a.starred ? t("Stern entfernen") : t("Mit Stern markieren")} aria-label={a.starred ? t("Stern entfernen") : t("Mit Stern markieren")}>
                          <Star size={13} weight={a.starred ? "fill" : "bold"} className={a.starred ? "text-yellow" : ""} />
                        </button>
                        <button type="button" className="rounded p-0.5 text-label-2 opacity-0 hover:bg-fill-1 group-hover:opacity-100 group-focus-within:opacity-100" onClick={() => toggleRead(a)}
                          title={a.read ? t("Als ungelesen markieren") : t("Als gelesen markieren")} aria-label={a.read ? t("Als ungelesen markieren") : t("Als gelesen markieren")}>
                          <Check size={13} weight={a.read ? "regular" : "bold"} />
                        </button>
                        {a.link !== null && (
                          <button type="button" className="rounded p-0.5 text-label-2 opacity-0 hover:bg-fill-1 group-hover:opacity-100 group-focus-within:opacity-100" onClick={() => open(a)}
                            title={t("Im Browser öffnen")} aria-label={t("Im Browser öffnen")}>
                            <ArrowSquareOut size={13} />
                          </button>
                        )}
                      </div>
                    </li>
                  );
                })}
              </ul>
            </section>
          ))
        )}
      </div>
    </div>
  );

  return (
    <div className="relative h-full">
      {list}
      {reading !== null && <ArticleReader key={reading} id={reading} onBack={back} onRead={onRead}
        onStar={(starred) => { update(reading, { starred }); void feeds.star(reading, starred); }} />}
    </div>
  );
}
