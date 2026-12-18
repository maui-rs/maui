import assert from "node:assert/strict";
import test from "node:test";
import { createFilePage } from "./adapter.ts";

test("only the active picker can change the file label", () => {
  const requests = [];
  const patches = [];
  const errors = [];
  const page = createFilePage(
    { chooseMessageFile: (args) => requests.push(args) },
    (patch) => patches.push(patch),
    (message) => errors.push(message),
  );
  assert.equal(page.data.canPick, true);
  page.choose();
  page.choose();
  requests[0].success({ tempFiles: [{ name: "old.png" }] });
  requests[1].success({ tempFiles: [{ name: "demo.png" }] });
  page.choose();
  requests[2].success({ tempFiles: [{ name: "demo.png" }] });
  page.choose();
  requests[3].fail({ errMsg: "chooseMessageFile:fail cancel" });
  page.choose();
  requests[4].fail({ errMsg: "permission denied" });
  page.choose();
  page.onUnload();
  requests[5].success({ tempFiles: [{ name: "late.png" }] });
  assert.deepEqual(patches, [{ fileName: "demo.png" }]);
  assert.deepEqual(errors, ["permission denied"]);
  assert.equal(createFilePage({}, assert.fail, assert.fail).data.canPick, false);
});
