import type { Notice } from "../../features/notices/history";
import { deleteNotice, receivePluginNotice } from "../../features/notices/store";
import { t } from "../../i18n";
import { isTaskbarWindow } from "../../lib/windowKind";
import { nav, openOn } from "../../notch/nav";
import { NOTICE_BUTTON, NoticeButton, useNoticeHover } from "../../notch/row/NoticeButton";
import { noticeCard } from "../../notch/row/NoticeCard";
import { notchOpen } from "../../notch/useNotchState";
import { settings } from "../../settings/store";
import { ArrowSquareOut, BookOpen, Broadcast, Check } from "../../ui/iconset";
import { barRequest } from "./barRequest";
import { chooseNotice, keywords } from "./noticeModel";
import { noticeWords } from "./noticeWords";
import { feeds, type Report } from "./service";

export async function notifyArticles(reports: Report[]) {
  if (!settings.get().notices.enabled || !reports.some((r) => r.arrivals?.length)) return;
  const { feeds: sources } = await feeds.list();
  const match = chooseNotice(reports, sources, keywords(noticeWords.get()));
  if (!match) return;
  const { article, site, count } = match;
  const title = article.title || t("(Ohne Titel)");
  const name = site || t("RSS-Feeds");
  receivePluginNotice({
    source: "plugin", appId: "holmlet:feeds", appName: t("RSS-Feeds"), at: Date.now(),
    title: count > 1 ? `${t("{n} neue Artikel", { n: count })} · ${name}` : title,
    body: count > 1 ? title : name,
    feedArticle: { id: article.id, linked: article.linked },
  });
}

export function startFeedNotices() {
  const reset = () => {
    if (barRequest.get().article !== null) barRequest.set({ article: null });
  };
  nav.subscribe(() => { if (nav.get().tabId !== "feeds") reset(); });
  notchOpen.subscribe(() => { if (!notchOpen.get()) reset(); });
  return feeds.onUpdated((reports) => void notifyArticles(reports).catch(console.error));
}

function read(n: Notice) {
  if (!n.feedArticle) return;
  const id = n.feedArticle.id;
  if (isTaskbarWindow) {
    void import("../../features/taskbar/panel").then(async ({ panel }) => {
      const current = panel.get();
      const { openFeedsPanel } = await import("./BarFace");
      if (current && current === panel.get()) openFeedsPanel(id, current.anchor);
    });
  } else {
    barRequest.set({ article: id });
    openOn("feeds");
  }
  deleteNotice(n.id);
}

// Keep the reader reachable from a notice even when its shortcut is hidden.
export function useNoticeReader<T extends { id: string }>(tab: string, visible: T[], find: (id: string) => T | undefined) {
  const request = barRequest.use();
  if (tab !== "feeds" || request.article === null || visible.some((t) => t.id === tab)) return;
  const reader = find(tab);
  if (reader) visible.push(reader);
}

function ReadButton({ notice }: { notice: Notice }) {
  const hover = useNoticeHover();
  return (
    <button type="button" className="pressable pointer-events-auto grid shrink-0 place-items-center rounded-full bg-fill-2 text-label hover:bg-fill-3"
      style={{ width: NOTICE_BUTTON, height: NOTICE_BUTTON }} title={t("Lesen")} aria-label={t("Lesen")}
      onPointerEnter={hover.onPointerEnter} onPointerLeave={hover.onPointerLeave}
      onClick={() => read(notice)}>
      <BookOpen size={14} weight="bold" />
    </button>
  );
}

export function FeedActions({ notice }: { notice: Notice }) {
  const article = notice.feedArticle;
  if (!article) return null;
  const act = (job: Promise<void>) => void job.then(() => deleteNotice(notice.id)).catch(console.error);
  return (
    <span className="inline-flex items-center gap-1.5">
      <ReadButton notice={notice} />
      <NoticeButton label={t("Als gelesen markieren")} onClick={() => act(feeds.mark([article.id], true))}>
        <Check size={14} weight="bold" />
      </NoticeButton>
      {article.linked && <NoticeButton label={t("Öffnen")} onClick={() => act(feeds.open(article.id))}>
        <ArrowSquareOut size={14} weight="bold" />
      </NoticeButton>}
    </span>
  );
}

export function feedPop(n: Notice, max: number) {
  const buttons = n.feedArticle?.linked ? 3 : 2;
  return noticeCard({
    key: `notice:${n.id}`, hue: "orange", icon: <Broadcast size={16} weight="bold" />,
    title: n.title, text: n.body, read: true, onOpen: () => read(n),
    actions: <FeedActions notice={n} />, actionsWidth: buttons * NOTICE_BUTTON + (buttons - 1) * 6,
  }, max);
}
