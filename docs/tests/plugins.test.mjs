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
    assert.doesNotMatch(
      listing,
      /catalog-hero|plugin-art|plugin-icon|\/_astro\//,
    );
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
      const { content, versions } = await json(
        "plugin-data/packages/" + name + ".json",
      );
      const zh = lang === "zh";
      const ids = ["readme"];
      if ((zh && content?.changelogZh) || content?.changelog)
        ids.push("changelog");
      if (content?.example) ids.push("example");
      ids.push("install", "versions");
      assert.deepEqual(
        [...page.matchAll(/id="tab-([a-z]+)"/g)].map((m) => m[1]),
        ids,
      );
      for (const id of ids)
        assert.ok(page.includes('aria-labelledby="tab-' + id + '"'));
      assert.ok(
        page.indexOf('id="tab-readme"') <
          page.indexOf('class="plugin-columns"'),
      );
      assert.doesNotMatch(page, /class="plugin-icon"/);
      const table = page.match(
        /<section id="versions"[^>]*>(.*?)<\/section>/s,
      )[1];
      assert.doesNotMatch(
        table,
        /href="https:\/\/crates\.io\/crates\/[^"]+\/versions/,
      );
      assert.equal((table.match(/scope="row"/g) ?? []).length, versions.length);
      for (const release of versions) {
        assert.ok(table.includes(name + "-" + release.number + ".crate"));
        if (release.yanked) assert.ok(table.includes(zh ? "已撤回" : "Yanked"));
      }
      if (content?.example) assert.ok(page.includes('data-language="rust"'));
      for (const dep of content?.dependencies ?? []) {
        const link = catalog.plugins.some((p) => p.name === dep)
          ? path + dep + "/"
          : "https://crates.io/crates/" + dep;
        assert.ok(page.includes('href="' + link + '"'));
      }
    }
    assert.equal(index.languages[lang].page_count, cards.length + 1);
  }
});
