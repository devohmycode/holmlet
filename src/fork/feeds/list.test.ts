import { test } from "node:test";
import assert from "node:assert/strict";
import { byDay, keyMove, merge, nextCursor, page, type Article } from "./list.ts";

const article = (id: number, at: number, more: Partial<Article> = {}): Article => ({ id, feed: 1, at, preview: "", read: false, starred: false, ...more });

test("pages follow each other newest first, each article once, ties broken by id", () => {
  const all = [article(1, 100), article(2, 200), article(3, 200), article(4, 300), article(5, 50)];
  const first = page(all, { limit: 2 }, () => null);
  assert.deepEqual(first.map((a) => a.id), [4, 3]);
  const second = page(all, { limit: 2, before: nextCursor(first, 2) }, () => null);
  assert.deepEqual(second.map((a) => a.id), [2, 1]);
  const third = page(all, { limit: 2, before: nextCursor(second, 2) }, () => null);
  assert.deepEqual(third.map((a) => a.id), [5]);
  assert.equal(nextCursor(third, 2), null, "a short page is the last");
});

test("filters keep one feed, one folder, the unread or the starred", () => {
  const all = [article(1, 1, { feed: 1 }), article(2, 2, { feed: 2, read: true }), article(3, 3, { feed: 2, starred: true })];
  const folderOf = (feed: number) => (feed === 2 ? 7 : null);
  assert.deepEqual(page(all, { limit: 9, feed: 1 }, folderOf).map((a) => a.id), [1]);
  assert.deepEqual(page(all, { limit: 9, folder: 7 }, folderOf).map((a) => a.id), [3, 2]);
  assert.deepEqual(page(all, { limit: 9, unread: true }, folderOf).map((a) => a.id), [3, 1]);
  assert.deepEqual(page(all, { limit: 9, starred: true }, folderOf).map((a) => a.id), [3]);
});

test("the list splits into days, each once", () => {
  const day = (s: number) => Math.floor(s / 100);
  const days = byDay([article(1, 250), article(2, 210), article(3, 150), article(4, 20)], day);
  assert.deepEqual(days.map((d) => [d.day, d.articles.map((a) => a.id)]), [[2, [1, 2]], [1, [3]], [0, [4]]]);
});

test("a refreshed first page adds the new articles in front and keeps the rest", () => {
  const list = [article(3, 30, { read: true }), article(2, 20), article(1, 10)];
  const merged = merge(list, [article(5, 50), article(4, 40), article(3, 30, { read: false })]);
  assert.deepEqual(merged.map((a) => a.id), [5, 4, 3, 2, 1]);
  assert.equal(merged[2].read, false, "a known article takes its fresh state");
});

test("keys", () => {
  assert.equal(keyMove("j"), "next");
  assert.equal(keyMove("ArrowUp"), "previous");
  assert.equal(keyMove("Enter"), "open");
  assert.equal(keyMove("o"), "browser");
  assert.equal(keyMove("m"), "read");
  assert.equal(keyMove("s"), "star");
  assert.equal(keyMove("x"), null);
});
