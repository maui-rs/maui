import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { test } from "node:test";

import { checkHeader } from "./header.mjs";

const dist = new URL("../dist-plugins/", import.meta.url);
const json = async (path) =>
  JSON.parse(await readFile(new URL(path, dist), "utf8"));

test("publishes just plugin pages, assets, package metadata and bilingual search", async () => {
  assert.deepEqual((await readdir(dist)).sort(), [
    "plugin-assets",
    "plugin-data",
    "plugin-search",
    "plugins",
    "zh",
  ]);
  assert.deepEqual(await readdir(new URL("zh/", dist)), ["plugins"]);
  const catalog = await json("plugin-data/catalog.json");
  const index = await json("plugin-search/pagefind-entry.json");
  for (const summary of catalog.plugins) {
    const { readme, versions, ...details } = await json(
      "plugin-data/packages/" + summary.name + ".json",
    );
    assert.deepEqual(details, summary);
    assert.equal(typeof readme, "string");
    assert.ok(Array.isArray(versions));
  }
  for (const lang of ["en", "zh"]) {
    const path = lang === "zh" ? "/zh/plugins/" : "/plugins/";
    const other = lang === "zh" ? "/plugins/" : "/zh/plugins/";
    const dir = new URL("." + path, dist);
    const listing = await readFile(new URL("index.html", dir), "utf8");
    checkHeader(listing, path, other, lang);
    assert.doesNotMatch(listing, /catalog-hero|plugin-art|\/_astro\//);
    assert.equal((listing.match(/type="search"/g) ?? []).length, 1);
    const cards = [...listing.matchAll(/class="plugin-card" href="([^"]+)"/g)];
    const dirs = (await readdir(dir, { withFileTypes: true })).filter((d) =>
      d.isDirectory(),
    );
    assert.equal(cards.length, dirs.length);
    assert.deepEqual(
      cards.map(([, href]) => href),
      catalog.plugins.map(({ name }) => path + name + "/"),
    );
    assert.equal(listing.includes('class="empty-plugins"'), !dirs.length);
    for (const [, href] of cards) {
      assert.ok(href.startsWith(path));
      const page = await readFile(
        new URL("." + href + "index.html", dist),
        "utf8",
      );
      assert.match(page, /data-pagefind-filter="section:plugins"/);
      assert.ok(
        page.includes('href="' + other + href.slice(path.length) + '"'),
      );
      for (const id of ["readme", "install", "versions"])
        assert.ok(page.includes('id="' + id + '"'));
    }
    assert.equal(index.languages[lang].page_count, cards.length + 1);
  }
});
