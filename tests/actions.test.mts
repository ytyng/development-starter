// Which action Enter and a row click run (src/lib/actions.ts)
import assert from "node:assert/strict";
import test from "node:test";
import { defaultAction } from "../src/lib/actions.ts";

const PATH = "/home/me/workspace/a";
const actionFor = (written: string | undefined, is_git_repo: boolean) =>
  defaultAction(
    { default_actions: written === undefined ? {} : { [PATH]: written }, menu_actions: [] },
    { path: PATH, is_git_repo },
  ).name;

test("the action written for the project runs", () => {
  assert.equal(actionFor("beckwell", true), "beckwell");
  assert.equal(actionFor("dagscape", true), "dagscape");
});

test("without a usable setting, Orca for a git repository and VSCode otherwise", () => {
  // unknown, not selectable as a default action, or not written at all
  for (const written of [undefined, "no-such-app", "copy-path"]) {
    assert.equal(actionFor(written, true), "orca", String(written));
    assert.equal(actionFor(written, false), "vscode", String(written));
  }
  // available only in git repositories
  for (const written of ["orca", "dagscape"]) {
    assert.equal(actionFor(written, false), "vscode", written);
  }
});
