import { useEffect, useMemo, useRef, useState } from "react";
import { locale, t } from "../../i18n";
import { feeds } from "../../platform/services";
import { isNative } from "../../platform/native";
import { ArrowSquareOut, CaretLeft, Star } from "../../ui/iconset";
import { articleDocument, webLink } from "./reader";
import type { FullArticle } from "./service";

// Parse in an inert template. Remove navigation targets before the frame loads, including for middle-click and context menus.
function prepare(content: string) {
  const template = document.createElement("template");
  template.innerHTML = content;
  template.content.querySelectorAll("base,meta,link,iframe,object,embed,form,style").forEach((el) => el.remove());
  const links: string[] = [];
  for (const a of template.content.querySelectorAll("a")) {
    const href = a.getAttribute("href");
    a.removeAttribute("href");
    a.removeAttribute("target");
    a.removeAttribute("data-link");
    if (href && webLink(href)) {
      a.dataset.link = String(links.push(href) - 1);
      a.setAttribute("role", "link");
      a.tabIndex = 0;
    }
  }
  const images: string[] = [];
  for (const img of template.content.querySelectorAll("img")) {
    const src = img.getAttribute("src") ?? "";
    img.removeAttribute("srcset");
    img.removeAttribute("data-image");
    if (!src.startsWith("data:")) img.removeAttribute("src");
    if (webLink(src) && new URL(src).protocol === "https:") img.dataset.image = String(images.push(src) - 1);
  }
  return { html: template.innerHTML, links, images };
}

interface Props {
  id: number;
  onBack: () => void;
  onRead: (article: FullArticle) => void;
  onStar: (starred: boolean) => void;
}

export function ArticleReader({ id, onBack, onRead, onStar }: Props) {
  const [article, setArticle] = useState<FullArticle>();
  const [failed, setFailed] = useState(false);
  const [show, setShow] = useState(false);
  const frame = useRef<HTMLIFrameElement>(null);
  const back = useRef<HTMLButtonElement>(null);
  const page = useMemo(() => prepare(article?.content ?? ""), [article?.content]);
  const allowed = show || !!article?.images;

  useEffect(() => {
    back.current?.focus({ preventScroll: true });
    let active = true;
    feeds.article(id).then((item) => {
      onRead(item);
      if (active) setArticle(item);
    }).catch(() => { if (active) setFailed(true); });
    return () => { active = false; };
  }, [id, onRead]);

  function key(e: KeyboardEvent) {
    if (!back.current?.getClientRects().length || e.altKey || e.ctrlKey || e.metaKey) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      onBack();
    } else if (e.key === "o" && webLink(article?.link)) {
      e.preventDefault();
      void feeds.open(id);
    }
  }

  useEffect(() => {
    window.addEventListener("keydown", key, true);
    return () => {
      window.removeEventListener("keydown", key, true);
    };
  }, [article?.link, id, onBack]);

  useEffect(() => {
    const observer = new MutationObserver(applyTheme);
    observer.observe(document.documentElement, { attributes: true, attributeFilter: ["style", "data-theme"] });
    return () => observer.disconnect();
  }, []);

  function applyTheme() {
    const body = frame.current?.contentDocument?.body;
    if (!body || !frame.current) return;
    const style = getComputedStyle(frame.current);
    body.style.color = style.color;
    body.style.setProperty("--link", style.getPropertyValue("--accent"));
    body.style.colorScheme = document.documentElement.dataset.theme === "light" ? "light" : "dark";
  }

  function loaded() {
    const doc = frame.current?.contentDocument;
    if (!doc) return;
    applyTheme();
    doc.onkeydown = key;
    for (const a of doc.querySelectorAll<HTMLAnchorElement>("a[data-link]")) {
      const url = page.links[Number(a.dataset.link)];
      const open = () => { if (url) void feeds.link(url); };
      a.onclick = open;
      a.onauxclick = (e) => { if (e.button === 1) open(); };
      a.onkeydown = (e) => { if (e.key === "Enter") open(); };
    }
    const images = Array.from(doc.querySelectorAll<HTMLImageElement>("img[data-image]"));
    for (const img of images) img.hidden = !allowed;
    if (!allowed) return;
    // Limit simultaneous native requests, and stop consuming the queue when the article closes.
    const load = async () => {
      while (doc === frame.current?.contentDocument && images.length) {
        const img = images.shift()!;
        const url = page.images[Number(img.dataset.image)];
        if (!url) continue;
        const src = await feeds.image(id, url).catch(() => null);
        if (src && doc === frame.current?.contentDocument) img.src = src;
      }
    };
    for (let i = 0; i < 2; i++) void load();
  }

  const title = article?.title || t("(Ohne Titel)");
  const star = article?.starred ? t("Stern entfernen") : t("Mit Stern markieren");
  const button = "shrink-0 rounded-full p-1.5 text-label-2 hover:bg-fill-1";
  return (
    <div className="absolute inset-0 z-20 flex flex-col gap-2 px-2">
      <header className="flex items-start gap-1">
        <button ref={back} type="button" className={button} title={t("Zur Artikelliste")} aria-label={t("Zur Artikelliste")} onClick={onBack}>
          <CaretLeft size={16} weight="bold" className="rtl:rotate-180" />
        </button>
        {article && <>
          <div className="min-w-0 flex-1">
            <h2 className="line-clamp-2 text-body font-bold text-label" dir="auto" title={title}>{title}</h2>
            <div className="flex gap-2 text-caption text-label-3">
              <span className="truncate" dir="auto">{[article.feedTitle || article.site, article.author].filter(Boolean).join(" · ")}</span>
              <time className="shrink-0">{new Date(article.at * 1000).toLocaleString(locale(), { dateStyle: "medium", timeStyle: "short" })}</time>
            </div>
          </div>
          <button type="button" className={button} title={star} aria-label={star} aria-pressed={article.starred}
            onClick={() => { setArticle({ ...article, starred: !article.starred }); onStar(!article.starred); }}>
            <Star size={16} weight={article.starred ? "fill" : "bold"} className={article.starred ? "text-yellow" : ""} />
          </button>
          {webLink(article.link) && <button type="button" className={button} title={t("Im Browser öffnen")} aria-label={t("Im Browser öffnen")} onClick={() => void feeds.open(id)}>
            <ArrowSquareOut size={16} />
          </button>}
        </>}
      </header>
      {!article ? <p role="status" className="grid flex-1 place-items-center text-body text-label-3">{failed ? t("Artikel konnte nicht geladen werden.") : t("Wird geladen …")}</p> : <>
        {!allowed && page.images.length > 0 && <div className="flex items-center justify-between rounded-lg bg-fill-1 px-3 py-1 text-caption text-label-2">
          {t("Externe Bilder blockiert")}
          <button type="button" className="font-semibold text-accent" onClick={() => setShow(true)}>{t("Anzeigen")}</button>
        </div>}
        <iframe key={String(allowed)} ref={frame} title={title} sandbox="allow-same-origin" referrerPolicy="no-referrer" className="min-h-0 w-full flex-1 border-0 text-label"
          srcDoc={articleDocument(page.html, allowed && !isNative)} onLoad={loaded} />
        {article.attachments.some((a) => webLink(a.url)) && <div className="flex max-h-14 shrink-0 flex-col overflow-y-auto border-t border-separator pt-1">
          {article.attachments.filter((a) => webLink(a.url)).map((a, i) => (
            <button type="button" key={i} className="truncate text-start text-caption text-accent hover:underline" title={a.url} onClick={() => void feeds.link(a.url)}>
              {t("Anhang")} · {new URL(a.url).pathname.split("/").pop() || a.url}
            </button>
          ))}
        </div>}
      </>}
    </div>
  );
}
