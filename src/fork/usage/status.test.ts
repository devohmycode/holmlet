import { test } from "node:test";
import assert from "node:assert/strict";
import { planLabel, readingAge, retryMinutes } from "./status.ts";

test("Codex plan IDs and older capitalized cache entries display the same commercial names", () => {
  for (const [plan, label] of [["prolite", "Pro"], ["pro", "Pro (More)"], ["promax", "Pro (Max)"], ["plus", "Plus"]]) {
    assert.equal(planLabel("codex", plan), label);
    assert.equal(planLabel("codex", plan[0].toUpperCase() + plan.slice(1)), label);
  }
  assert.equal(planLabel("claude", "Max"), "Max");
  assert.equal(planLabel("cursor", "Pro"), "Pro");
  assert.equal(planLabel("codex", "Team"), "Team");
});

test("rate limit countdown uses the cache deadline and never announces an early retry", () => {
  const now = Date.UTC(2026, 11, 13, 16, 31, 53);
  const retry = Date.UTC(2026, 11, 13, 16, 36, 22);
  assert.equal(retryMinutes(retry, now), 5);
  assert.equal(retryMinutes(retry, retry - 60_000), 1);
  assert.equal(retryMinutes(retry, retry - 59_999), 0);
  assert.equal(retryMinutes(retry, retry - 1), 0);
  assert.equal(retryMinutes(retry, retry), null);
  assert.equal(retryMinutes(retry, retry + 1), null);
  assert.equal(retryMinutes(undefined, now), null);
  assert.equal(retryMinutes(null, now), null);
});

test("local log and quota ages are independent even during a quota pause", () => {
  const now = Date.UTC(2026, 11, 13, 16, 31, 56);
  assert.equal(readingAge(now, Date.UTC(2026, 11, 13, 15, 57, 56)), 34 * 60_000);
  assert.equal(readingAge(now, now - 7_000), 7_000);
  assert.equal(readingAge(now, now + 5_000), 0);
});
