import { useEffect, useState } from "react";
import { t } from "../../i18n";
import { Marquee } from "../../notch/row/Marquee";
import { measureText } from "../../notch/row/measure";
import { settings, updateSettings } from "../../settings/store";
import { Group, Row, Segmented, Switch } from "../../ui/controls";
import { Broadcast } from "../../ui/iconset";
import { feeds, type Folder } from "./service";
import { newest, unreadCount, type FeedRowOptions } from "./rowModel";

async function caption(options: FeedRowOptions) {
  const sources = await feeds.list();
  const folders = options.folders.filter((id) => sources.folders.some((folder) => folder.id === id));
  if (!options.latest) return String(unreadCount(sources.feeds, folders));
  const pages = await Promise.all((folders.length ? folders : [null]).map((folder) => feeds.articles({ folder, limit: 1 })));
  const article = newest(pages.flat());
  return article ? article.title || t("(Ohne Titel)") : "";
}

export function useFeedPart(enabled: boolean, options: FeedRowOptions) {
  const [text, setText] = useState("");
  useEffect(() => {
    setText("");
    if (!enabled) return;
    let version = 0;
    const refresh = () => {
      const current = ++version;
      void caption(options).then((value) => { if (current === version) setText(value); }).catch(() => {});
    };
    const stop = feeds.onUpdated(refresh);
    const channel = typeof BroadcastChannel === "undefined" ? null : new BroadcastChannel("holmlet-feeds-changed");
    if (channel) channel.onmessage = refresh;
    refresh();
    return () => { version++; stop(); channel?.close(); };
  }, [enabled, options]);

  if (!enabled || !text) return null;
  const textWidth = measureText(text);
  const width = Math.min(160, textWidth);
  return {
    width: 18 + width,
    draw: (paused: boolean) => (
      <div className="flex items-center gap-1" title={options.latest ? text : t("Ungelesene Artikel")}>
        <Broadcast size={14} weight="bold" className="shrink-0 text-label" />
        <Marquee key={text} text={text} width={width} textWidth={textWidth} paused={paused} endless={options.latest} />
      </div>
    ),
  };
}

export function FeedPartSettings({ folders }: { folders: Folder[] }) {
  const { closed } = settings.use();
  const options = closed.feedRow;
  const enabled = closed.parts.feeds;
  const change = (patch: Partial<FeedRowOptions>) => updateSettings(({ closed }) => ({
    closed: { ...closed, feedRow: { ...closed.feedRow, ...patch } },
  }));
  const selected = options.folders.filter((id) => folders.some((f) => f.id === id));
  return (
    <Group title={t("Geschlossene Leiste")}>
      <Row label={t("RSS-Feeds")}>
        <Switch label={t("RSS-Feeds")} checked={enabled} onChange={(feeds) => updateSettings(({ closed }) => ({
          closed: { ...closed, parts: { ...closed.parts, feeds } },
        }))} />
      </Row>
      {enabled && <>
        <Row label={t("Anzeigen")}>
          <Segmented id="feed-row-mode" label={t("Anzeigen")} size="sm" value={options.latest ? "latest" : "count"}
            options={[{ value: "count", label: t("Ungelesene Artikel") }, { value: "latest", label: t("Neuester Artikel") }]}
            onChange={(value) => change({ latest: value === "latest" })} />
        </Row>
        {folders.length > 0 && <Row label={t("Alle Feeds")}>
          <Switch label={t("Alle Feeds")} checked={!selected.length} onChange={(all) => change({ folders: all ? [] : [folders[0].id] })} />
        </Row>}
        {folders.map((folder) => (
          <Row key={folder.id} label={folder.name}>
            <Switch label={folder.name} checked={selected.includes(folder.id)} onChange={(on) => change({
              folders: on ? [...selected, folder.id] : selected.filter((id) => id !== folder.id),
            })} />
          </Row>
        ))}
      </>}
    </Group>
  );
}
