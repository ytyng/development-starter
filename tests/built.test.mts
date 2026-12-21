// The second line of the About window. Run with `npm test`.
import assert from "node:assert/strict";
import { test } from "node:test";
import { builtLine, zoneName } from "../src/lib/built.ts";

// Dates are made from local values: the CI runs in UTC, and an epoch would give a different local time
// on every machine
test("builtLine pads the date and time and ends with the zone", () => {
  assert.equal(builtLine(new Date(2026, 0, 3, 4, 5), "JST"), "(2026-01-03 04:05 JST)");
  assert.equal(builtLine(new Date(2026, 11, 13, 23, 59, 59), "+04"), "(2026-12-13 23:59 +04)");
});

test("builtLine uses the WebView's zone name when the OS gave none", () => {
  const date = new Date(2026, 11, 3, 10, 20);
  assert.equal(builtLine(date, null), `(2026-12-03 10:20 ${zoneName(date)})`.replace(" )", ")"));
});
