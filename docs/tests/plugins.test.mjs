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
    const { readme, versions, content, ...details } = await json(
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
    if (cards.length) assert.match(listing, /id="plugin-kind"/);
    for (const [i, [, href]] of cards.entries()) {
      assert.ok(href.startsWith(path));
      const page = await readFile(
        new URL("." + href + "index.html", dist),
        "utf8",
      );
      const { kind, name } = catalog.plugins[i];
      const ui = kind === "ui";
      const label = ui
        ? lang === "zh"
          ? "UI 组件库"
          : "UI library"
        : lang === "zh"
          ? "平台插件"
          : "Platform plugin";
      assert.ok(listing.includes('data-kind="' + kind + '"'));
      assert.ok(listing.includes(label));
      assert.ok(page.includes(label));
      assert.ok(page.includes("maui add " + name));
      assert.ok(
        page.includes("<dt>" + (ui ? "maui" : "maui_plugin") + "</dt>"),
      );
      assert.ok(
        page.includes("extensions/#" + (ui ? "ui-libraries" : "services")),
      );
      if (ui)
        assert.doesNotMatch(
          page,
          /<dt>maui_plugin<\/dt>|extensions\/#services/,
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
