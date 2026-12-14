import { test } from "node:test";
import assert from "node:assert/strict";
import { highlights, matches, searchTerms } from "./search.ts";

test("only the last word is a prefix and matching ignores accents", () => {
  const terms = searchTerms("  café   lun ");
  assert.ok(matches("Cafe on the lunar surface", terms));
  assert.ok(!matches("Cafeteria lunar", terms));
  assert.ok(!matches("Cafe at noon", terms));
});

test("highlighting preserves the original plain text, punctuation and Unicode", () => {
  const text = "<b>Café</b> — lune, LUNAIRE!";
  const runs = highlights(text, searchTerms("cafe lun"));
  assert.equal(runs.map((r) => r.text).join(""), text);
  assert.deepEqual(runs.filter((r) => r.hit).map((r) => r.text), ["Café", "lune", "LUNAIRE"]);
});
