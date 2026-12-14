// Settings > Feeds: subscribing by a site's or a feed's address (the feed is found when the address is a page), the feeds in
// their folders with their state, each one's name, folder, interval and remote images, and the subscriptions in and out as OPML.

import { useCallback, useEffect, useState } from "react";
import { locale, t } from "../../i18n";
import { feeds } from "../../platform/services";
import { Button, Group, Row, Select, Switch, TextField } from "../../ui/controls";
import { setNoticesEnabled } from "../../features/notices/store";
import { settings } from "../../settings/store";
import { noticeWords } from "./noticeWords";
import { FeedPartSettings } from "./FeedPart";
import type { Candidate, Feed, Folder } from "./service";
import { errorKey } from "./errors";

const NONE = "none";
const INTERVALS = [15, 30, 60, 180, 360, 1440];

function intervalName(minutes: number): string {
  return minutes < 60 ? t("Alle {n} Min.", { n: minutes }) : t("Alle {n} Std.", { n: minutes / 60 });
}

/** "5 minutes ago", in the interface's language. */
function ago(seconds: number): string {
  const rtf = new Intl.RelativeTimeFormat(locale(), { numeric: "auto" });
  const diff = seconds - Date.now() / 1000;
  const steps: [number, Intl.RelativeTimeFormatUnit][] = [[60, "second"], [3600, "minute"], [86400, "hour"], [Infinity, "day"]];
  const [, unit] = steps.find(([limit]) => Math.abs(diff) < limit) ?? steps[3];
  const size = { second: 1, minute: 60, hour: 3600, day: 86400 }[unit as "second" | "minute" | "hour" | "day"];
  return rtf.format(Math.round(diff / size), unit);
}

function errorText(code: string): string {
  return t(errorKey(code));
}

export function FeedsSettings() {
  const [lists, setLists] = useState<{ feeds: Feed[]; folders: Folder[] }>({ feeds: [], folders: [] });
  const words = noticeWords.use();
  const live = settings.use().notices.enabled;
  const [address, setAddress] = useState("");
  const [folder, setFolder] = useState(NONE);
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState("");
  const [choices, setChoices] = useState<Candidate[]>([]);
  const [newFolder, setNewFolder] = useState("");
  const [note, setNote] = useState("");

  const load = useCallback(() => void feeds.list().then(setLists).catch(() => {}), []);
  useEffect(load, [load]);
  useEffect(() => feeds.onUpdated(load), [load]);

  const folderValue = folder === NONE ? null : Number(folder);
  const subscribe = (url: string) => {
    setChoices([]);
    void feeds.subscribe(url, folderValue).then(() => {
      setAddress("");
      load();
    }, (e) => setProblem(errorText(String(e))));
  };
  const find = () => {
    if (!address.trim() || busy) return;
    setBusy(true);
    setProblem("");
    setChoices([]);
    feeds.discover(address).then((found) => {
      if (!found.length) setProblem(t("Kein Feed unter dieser Adresse."));
      else if (found.length === 1) subscribe(found[0].url);
      else setChoices(found);
    }, (e) => setProblem(errorText(String(e)))).finally(() => setBusy(false));
  };
  const edit = (feed: number, change: Parameters<typeof feeds.edit>[1]) => void feeds.edit(feed, change).then(load);
  const remove = (feed: Feed) => void feeds.remove(feed.id).then(load);
  const addFolder = () => {
    if (!newFolder.trim()) return;
    void feeds.addFolder(newFolder).then(() => {
      setNewFolder("");
      load();
    });
  };
  const importOpml = () => {
    setNote("");
    feeds.importOpml().then((added) => {
      if (added == null) return;
      setNote(added ? t("{n} Feeds hinzugefügt.", { n: added }) : t("Keine neuen Feeds in der Datei."));
      load();
    }, (e) => setNote(String(e) === "empty" ? t("Keine neuen Feeds in der Datei.") : t("Fehler")));
  };
  const exportOpml = () => void feeds.exportOpml().then((path) => setNote(t("Gespeichert: {path}", { path })), () => setNote(t("Fehler")));

  const folderOptions = [{ value: NONE, label: t("Ohne Ordner") }, ...lists.folders.map((d) => ({ value: String(d.id), label: d.name }))];
  const intervalOptions = [{ value: NONE, label: t("Standard") }, ...INTERVALS.map((m) => ({ value: String(m), label: intervalName(m) }))];
  const groups = [...lists.folders.map((d) => ({ folder: d as Folder | null, items: lists.feeds.filter((f) => f.folder === d.id) })),
    { folder: null, items: lists.feeds.filter((f) => f.folder == null) }];

  return (
    <>
      <Group title={t("Abonnements")}>
        <Row label={t("Hinzufügen")} hint={problem || undefined}>
          <TextField value={address} onChange={setAddress} onSubmit={find} placeholder={t("Adresse einer Website oder eines Feeds")} width="w-56" invalid={!!problem} />
          <Select value={folder} options={folderOptions} onChange={setFolder} width="8rem" />
          <Button primary disabled={busy || !address.trim()} onClick={find}>{t("Hinzufügen")}</Button>
        </Row>
        {choices.length > 0 && (
          <Row label={t("Mehrere Feeds gefunden. Welcher?")}>
            <div className="flex flex-wrap justify-end gap-1">
              {choices.map((c) => <Button key={c.url} onClick={() => subscribe(c.url)}>{c.title || c.url}</Button>)}
            </div>
          </Row>
        )}
      </Group>

      {!lists.feeds.length ? (
        <Group><Row label={t("Noch keine Feeds.")} /></Group>
      ) : (
        groups.filter((g) => g.folder || g.items.length).map(({ folder: d, items }) => (
          <Group key={d?.id ?? NONE} title={d ? d.name : t("Ohne Ordner")}>
            {d && <FolderRow folder={d} load={load} />}
            {items.map((f) => (
              <FeedRow key={f.id} feed={f} folderOptions={folderOptions} intervalOptions={intervalOptions} edit={edit} remove={remove} />
            ))}
          </Group>
        ))
      )}

      <Group title={t("Ordner")}>
        <Row label={t("Neuer Ordner")}>
          <TextField value={newFolder} onChange={setNewFolder} onSubmit={addFolder} placeholder={t("Ordnername")} />
          <Button disabled={!newFolder.trim()} onClick={addFolder}>{t("Hinzufügen")}</Button>
        </Row>
      </Group>

      <Group title={t("Mitteilungen")}>
        {!live && <Row label={t("Live-Mitteilungen sind aus")}>
          <Button onClick={() => setNoticesEnabled(true)}>{t("Einschalten")}</Button>
        </Row>}
        <Row label={t("Schlüsselwörter im Titel")} hint={t("Durch Kommas trennen. Treffer gelten für alle Feeds.")}>
          <TextField value={words} onChange={(value) => noticeWords.set(value)} placeholder={t("Schlüsselwörter im Titel")} width="w-56" />
        </Row>
      </Group>
      <FeedPartSettings folders={lists.folders} />
      <Group title={t("Abonnements als OPML")}>
        <Row label="OPML" hint={note || undefined}>
          <Button onClick={importOpml}>{t("Importieren")}</Button>
          <Button onClick={exportOpml} disabled={!lists.feeds.length}>{t("Exportieren")}</Button>
        </Row>
      </Group>
    </>
  );
}

function FeedRow(props: {
  feed: Feed;
  folderOptions: { value: string; label: string }[];
  intervalOptions: { value: string; label: string }[];
  edit: (feed: number, change: Parameters<typeof feeds.edit>[1]) => void;
  remove: (feed: Feed) => void;
}) {
  const f = props.feed;
  const [name, setName] = useState(f.name ?? "");
  useEffect(() => setName(f.name ?? ""), [f.name]);
  const state = f.suspended
    ? t("Gibt es nicht mehr")
    : f.error
      ? `${t("Fehler")}: ${errorText(f.error)}`
      : f.fetchedAt
        ? t("Zuletzt abgerufen: {t}", { t: ago(f.fetchedAt) })
        : t("Noch nicht abgerufen");
  const rename = () => {
    if ((name.trim() || null) !== (f.name ?? null)) props.edit(f.id, { kind: "name", value: name.trim() || null });
  };
  return (
    <>
      <Row label={<span dir="auto">{f.title || f.address}</span>} hint={<><span dir="auto">{f.address}</span> · {state}</>}>
        {f.suspended && <Button onClick={() => props.edit(f.id, { kind: "resume" })}>{t("Fortsetzen")}</Button>}
        <Button onClick={() => void feeds.refresh(f.id)}>{t("Aktualisieren")}</Button>
        <Confirm label={t("Abbestellen")} onConfirm={() => props.remove(f)} />
      </Row>
      <Row label={t("Name")}>
        <TextField value={name} onChange={setName} onSubmit={rename} onBlur={rename} placeholder={f.title || f.address} />
      </Row>
      <Row label={t("Ordner")}>
        <Select value={f.folder == null ? NONE : String(f.folder)} options={props.folderOptions} width="10rem"
          onChange={(v) => props.edit(f.id, { kind: "folder", value: v === NONE ? null : Number(v) })} />
      </Row>
      <Row label={t("Abruf")}>
        <Select value={f.interval == null ? NONE : String(f.interval)} options={props.intervalOptions} width="10rem"
          onChange={(v) => props.edit(f.id, { kind: "interval", value: v === NONE ? null : Number(v) })} />
      </Row>
      <Row label={t("Mitteilungen")}>
        <Switch checked={!!f.notices} onChange={(value) => props.edit(f.id, { kind: "notices", value })} label={t("Mitteilungen")} />
      </Row>
      <Row label={t("Bilder von außen zeigen")}>
        <Switch checked={!!f.images} onChange={(v) => props.edit(f.id, { kind: "images", value: v })} label={t("Bilder von außen zeigen")} />
      </Row>
    </>
  );
}

/** A folder's name, renamed where it is shown, and its removal; its feeds stay, out of any folder. */
function FolderRow({ folder, load }: { folder: Folder; load: () => void }) {
  const [name, setName] = useState(folder.name);
  useEffect(() => setName(folder.name), [folder.name]);
  const rename = () => {
    if (name.trim() && name.trim() !== folder.name) void feeds.renameFolder(folder.id, name).then(load);
    else setName(folder.name);
  };
  return (
    <Row label={t("Ordnername")}>
      <TextField value={name} onChange={setName} onSubmit={rename} onBlur={rename} />
      <Confirm label={t("Löschen")} onConfirm={() => void feeds.removeFolder(folder.id).then(load)} />
    </Row>
  );
}

/** A button that asks once more before it acts: the first press turns it into "Confirm" for a few seconds. */
function Confirm({ label, onConfirm }: { label: string; onConfirm: () => void }) {
  const [asking, setAsking] = useState(false);
  useEffect(() => {
    if (!asking) return;
    const id = window.setTimeout(() => setAsking(false), 4000);
    return () => window.clearTimeout(id);
  }, [asking]);
  return asking ? (
    <Button primary onClick={() => { setAsking(false); onConfirm(); }}>{t("Bestätigen")}</Button>
  ) : (
    <Button onClick={() => setAsking(true)}>{label}</Button>
  );
}
