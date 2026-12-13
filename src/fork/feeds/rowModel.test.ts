import assert from "node:assert/strict";
import { test } from "node:test";
import { headlines, newest, rowOptions, unreadCount } from "./rowModel.ts";
import { TASKBAR_DEFAULTS } from "../../features/taskbar/model.ts";
import { opensInBar } from "../../features/taskbar/panelModel.ts";
import { CLOSED_DEFAULTS, normalizeClosed, partTool } from "../../notch/row/parts.ts";

test("the feeds part is opt-in, opens the reader in the notch and in the bar", () => {
  assert.equal(CLOSED_DEFAULTS.parts.feeds, false);
  assert.equal(partTool("feeds"), "feeds");
  assert.ok(!Object.values(TASKBAR_DEFAULTS.zones).flat().includes("feeds"));
  assert.ok(opensInBar({ kind: "tool", tool: "feeds" }));
  assert.deepEqual(normalizeClosed({}).feedRow, { latest: false, folders: [] });
});

test("folder choices count each feed once, including loose feeds only for all", () => {
  const feeds = [{ unread: 2 }, { folder: 3, unread: 4 }, { folder: 2, unread: 10 }];
  assert.equal(unreadCount(feeds, []), 16);
  const options = rowOptions({ latest: true, folders: [3, 3, -1, "2"] });
  assert.deepEqual(options, { latest: true, folders: [3] });
  assert.equal(unreadCount(feeds, options.folders), 4);
  assert.equal(unreadCount(feeds, [2, 3]), 14);
  assert.equal(newest([{ at: 10, id: 2 }, { at: 8, id: 7 }, { at: 10, id: 3 }])?.id, 3);
  assert.equal(newest([]), undefined);
  assert.deepEqual(headlines([{ at: 9, id: 2 }, { at: 11, id: 4 }, { at: 11, id: 5 }, { at: 8, id: 1 }]).map((a) => a.id), [5, 4]);
});
