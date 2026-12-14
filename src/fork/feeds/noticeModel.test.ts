import assert from "node:assert/strict";
import { test } from "node:test";
import { chooseNotice, keywords } from "./noticeModel.ts";

const sources = [
  { id: 1, address: "https://orbit.example/feed" },
  { id: 2, address: "https://notes.example/rss", notices: true, title: "Field Notes" },
];
const first = { id: 1, at: 20, title: "A summer evening", linked: true };
const second = { id: 2, at: 10, title: null, linked: false };

test("notices are opt-in, skip snapshots and ignore removed feeds", () => {
  assert.equal(chooseNotice([{ feed: 2 }], sources, []), null);
  assert.equal(chooseNotice([{ feed: 1, arrivals: [first] }], sources, keywords(" , ")), null);
  assert.equal(chooseNotice([{ feed: 3, arrivals: [first] }], sources, ["summer"]), null);
});

test("keywords match title substrings once across case and Unicode forms", () => {
  const words = keywords(" SUMMER,summer, Café ،evening，");
  assert.deepEqual(words, ["summer", "café", "evening"]);
  const article = { ...first, title: "CAFE\u0301 in summer" };
  assert.deepEqual(chooseNotice([{ feed: 1, arrivals: [article, second] }], sources, words), { article, count: 1, site: "orbit.example" });
});

test("a round groups opted-in feeds and keyword matches by date then id", () => {
  const latest = { ...second, at: first.at };
  const reports = [{ feed: 2, arrivals: [latest, { ...second, id: 4 }] }, { feed: 1, arrivals: [first] }];
  assert.deepEqual(chooseNotice(reports, sources, ["summer"]), { article: latest, count: 3, site: "Field Notes" });
  assert.equal(chooseNotice(reports, sources, [])?.count, 2);
});
