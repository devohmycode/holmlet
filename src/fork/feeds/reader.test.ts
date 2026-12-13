import { test } from "node:test";
import assert from "node:assert/strict";
import { articleDocument, webLink } from "./reader.ts";

test("the article policy precedes the markup and permits remote images only by consent", () => {
  for (const allow of [false, true]) {
    const doc = articleDocument("<p>Example</p>", allow);
    const policy = doc.slice(0, doc.indexOf("<p>Example"));
    assert.ok(policy.includes("default-src 'none'; script-src 'none'"));
    assert.ok(policy.includes(allow ? "img-src data: https:;" : "img-src data:;"));
    assert.ok(policy.includes("base-uri 'none'; form-action 'none'"));
    assert.equal(policy.includes("https:"), allow);
  }
});

test("only web links can leave the reader", () => {
  for (const value of ["javascript:alert(1)", "file:///test", "data:text/html,test", "relative", null]) assert.equal(webLink(value), false);
  for (const value of ["https://example.org", "http://example.org/post"]) assert.equal(webLink(value), true);
});
