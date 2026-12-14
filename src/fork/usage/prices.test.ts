import { test } from "node:test";
import assert from "node:assert/strict";
import { cost, findPrices, normalizeModel, type TokenCounts } from "../../features/usage/pricing.ts";
import { totals, byModel, sumRows, type TokenBucket } from "../../features/usage/tokens.ts";
import type { PriceCatalog } from "./prices.ts";

const million: TokenCounts = { input: 1e6, output: 1e6, cacheRead: 1e6, cacheWrite: 0, cacheWrite1h: 0 };

test("offline prices cover Astra, Sol, Claude cache reads and both Claude write durations", () => {
  for (const id of ["gpt-6.3-astra", "gpt-6.2-astra"]) {
    assert.equal(cost(id, 2, million, {}), 48.4);
    assert.equal(cost(id, 3, million, {}), 76.8);
  }
  assert.equal(cost("gpt-6.2-sol", 3, million, {}), 19.2);
  assert.equal(cost("claude-sonnet-5-5", 0, million, {}), 12.1);
  for (const id of ["claude-fable-5.2", "claude-mythos-5-2"]) {
    assert.equal(cost(id, 3, { ...million, cacheWrite: 1e6, cacheWrite1h: 1e6 }, {}), 74.2);
  }
  assert.equal(normalizeModel("openai/gpt-6.3-astra-2026-12-11"), "gpt-6.3-astra");
});

test("auto-review has tokens but no cost or unpriced flag", () => {
  const bucket: TokenBucket = { ...million, model: "codex-auto-review", at: 1, band: 3 };
  const free = totals([bucket], 0, {});
  assert.equal(free.tokens, 3e6);
  assert.equal(free.unpriced, 0);
  assert.equal(free.cost, 0);
  const mixed = totals([bucket, { ...bucket, model: "gpt-6.3-astra" }], 0, {});
  assert.equal(mixed.cost, 76.8);
  assert.equal(mixed.unpriced, 0);
  assert.equal(totals([{ ...bucket, model: "unknown" }], 0, {}).unpriced, 3e6);
});

test("model rows and card totals share automatic rates, manual overrides and tier fallback", () => {
  const model = "gpt-6.3-astra";
  const catalog: PriceCatalog = { updatedAt: 123, prices: {
    [model]: { input: 3, output: 6, cacheRead: 1 },
    "claude-new": { input: 5, output: 20, above: { band: 1, prices: { input: 10, output: 40 } } },
  } };
  const manual = { [model]: { input: 1, output: 2, cacheRead: 0.5 } };
  assert.equal(findPrices(model, {}, catalog)?.manual, false);
  assert.equal(findPrices(model, manual, catalog)?.manual, true);
  assert.equal(cost(model, 3, million, {}, catalog), 76.8);
  assert.equal(cost(model, 3, million, manual, catalog), 3.5);
  const buckets = [
    { ...million, model, band: 0, at: 123 },
    { ...million, model: "claude-new", band: 1, at: 123 },
  ];
  const report = { since: 0, tools: [{ id: "codex" as const, found: true, files: 1, unreadable: 0, buckets }] };
  const rows = byModel(report, new Set(["codex"]), 0, {}, catalog);
  assert.deepEqual(sumRows(rows), totals(buckets, 0, {}, catalog));
  assert.equal(sumRows(rows).cost, 61);
  assert.equal(totals(buckets, 0, manual, catalog).cost, 54.5);
  assert.equal(cost("claude-new", 1, million, {}), null);
});
