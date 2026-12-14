import { test } from "node:test";
import assert from "node:assert/strict";
import type { UsageProvider, UsageId } from "../../platform/services";
import { normalizeCards } from "../../features/usage/cards.ts";
import { claudeInterval, createQuotaPoller, nextClaudePoll, type UsageState } from "./polling.ts";

const reading = (id: UsageId): UsageProvider => ({ id, plan: null, windows: [], error: null, updatedAt: Date.now() });
function deferred() {
  let resolve!: (p: UsageProvider[]) => void;
  const promise = new Promise<UsageProvider[]>((done) => { resolve = done; });
  return { promise, resolve };
}
const flush = () => new Promise<void>((done) => setImmediate(done));

test("an existing installation gets 60 seconds and only the offered intervals survive", () => {
  assert.equal(normalizeCards({}).claudeIntervalSecs, 60);
  assert.equal(normalizeCards({ claudeIntervalSecs: 300 }).claudeIntervalSecs, 300);
  for (const bad of [0, -1, 1, 29, 61, 3600, "30", null]) assert.equal(claudeInterval(bad), 60);
});

test("Claude keeps polling alone in the background without dropping other providers", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 1_000_000 });
  const calls: string[] = [];
  let last!: UsageState;
  const poller = createQuotaPoller(async (ids) => {
    calls.push(ids.join());
    return ids.map(reading);
  }, (state) => { last = state; });
  poller.configure(["codex", "claude"], false, 60);
  await flush();
  assert.deepEqual(calls, ["claude"]);
  t.mock.timers.tick(59_999);
  assert.equal(calls.length, 1);
  t.mock.timers.tick(1);
  await flush();
  assert.deepEqual(calls, ["claude", "claude"]);
  poller.configure(["codex", "claude"], true, 60);
  await flush();
  assert.deepEqual(calls, ["claude", "claude", "codex"]);
  poller.configure(["codex", "claude"], false, 60);
  t.mock.timers.tick(60_000);
  await flush();
  assert.deepEqual(last.providers.map((p) => [p.id, p.updatedAt]), [["codex", 1_060_000], ["claude", 1_120_000]]);
  assert.deepEqual(calls, ["claude", "claude", "codex", "claude"]);
  poller.configure(["codex"], false, 60);
  t.mock.timers.tick(600_000);
  assert.equal(calls.length, 4);
  assert.deepEqual(last.providers.map((p) => p.id), ["codex"]);
});

test("Claude obeys the server deadline and resumes independently of a slow visible provider", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 100_000 });
  let calls = 0;
  const other = deferred();
  let last!: UsageState;
  const poller = createQuotaPoller(async (ids) => {
    if (ids[0] !== "claude") return other.promise;
    calls++;
    return calls === 1 ? [{ ...reading("claude"), updatedAt: 1234, error: "rate-limited", retryAt: 340_000 }] : [reading("claude")];
  }, (state) => { last = state; });
  poller.configure(["claude", "gemini"], true, 60);
  await flush();
  t.mock.timers.tick(239_999);
  assert.equal(calls, 1);
  assert.equal(last.providers[0].updatedAt, 1234);
  t.mock.timers.tick(1);
  await flush();
  assert.equal(calls, 2);
  assert.equal(last.providers[0].updatedAt, 340_000);
  other.resolve([reading("gemini")]);
  await flush();
  assert.equal(last.providers.length, 2);
  assert.equal(last.loading, false);
  assert.equal(nextClaudePoll({ ...reading("claude"), updatedAt: 335_000 }, 340_000, 30), 365_000);
});

test("changed interval is applied immediately and disabling ignores late responses", async (t) => {
  t.mock.timers.enable({ apis: ["Date", "setTimeout"], now: 1_000_000 });
  const pending = deferred();
  const calls: number[] = [];
  let last!: UsageState;
  const poller = createQuotaPoller(async (_, interval) => {
    calls.push(interval);
    return calls.length === 3 ? pending.promise : [reading("claude")];
  }, (state) => { last = state; });
  poller.configure(["claude"], false, 60);
  await flush();
  poller.configure(["claude"], false, 30);
  await flush();
  t.mock.timers.tick(30_000);
  assert.deepEqual(calls, [60, 30, 30]);
  poller.configure([], false, 30);
  pending.resolve([reading("claude")]);
  await flush();
  t.mock.timers.tick(120_000);
  assert.equal(calls.length, 3);
  assert.deepEqual(last.providers, []);
  assert.equal(last.loading, false);
});
