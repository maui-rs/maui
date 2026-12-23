import { test } from "node:test";
import assert from "node:assert/strict";
import { pluginReadme } from "../plugins/plugin-readme.mjs";

test("plugin READMEs keep code, tables and HTTPS links without loading third-party content", () => {
  const html = pluginReadme(
    [
      "# Package",
      "[Reference](https://docs.rs/example)",
      "![Badge](https://example.org/badge.svg)",
      "<iframe src='https://example.org/embed'></iframe>",
      "",
      "| Target | API |",
      "| --- | --- |",
      "| Android | 21 |",
      "",
      "```rust",
      "let value = a < b;",
      "```",
    ].join("\n"),
  );
  assert.match(html, /<h2>Package<\/h2>/);
  assert.match(html, /href="https:\/\/docs.rs\/example"/);
  assert.match(html, /<table>/);
  assert.match(html, /data-language="rust"/);
  assert.match(html, /let value = a (?:&#x3C;|&lt;) b;/);
  assert.doesNotMatch(html, /<iframe|<img|example.org/);
});
