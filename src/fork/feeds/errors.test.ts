import { test } from "node:test";
import assert from "node:assert/strict";
import { errorKey } from "./errors.ts";

test("a site that refuses or slows down is not an address without a feed", () => {
  assert.equal(errorKey("busy"), "Die Website bremst gerade die Abrufe. Später erneut versuchen.");
  assert.equal(errorKey("denied"), "Die Website verweigert den Zugriff.");
  assert.equal(errorKey("too-large"), "Der Feed ist zu groß.");
  assert.equal(errorKey("offline"), "Offline");
  for (const code of ["not-found", "not-a-feed", "failed", "redirects", "bad-address"]) assert.equal(errorKey(code), "Kein Feed unter dieser Adresse.");
});
