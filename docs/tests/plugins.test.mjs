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
    const { readme, versions, content, downloadHistory, ...details } =
      await json("plugin-data/packages/" + summary.name + ".json");
    assert.deepEqual(details, summary);
    assert.equal(typeof readme, "string");
    assert.ok(Array.isArray(versions));
    assert.match(downloadHistory.start, /^\d{4}-\d{2}-\d{2}$/);
    assert.ok(
      downloadHistory.daily.length > 0 && downloadHistory.daily.length <= 90,
    );
    assert.ok(
      downloadHistory.daily.every((n) => Number.isSafeInteger(n) && n >= 0),
    );
    assert.ok(
      downloadHistory.daily.reduce((a, b) => a + b, 0) <= summary.downloads,
    );
  }
  for (const lang of ["en", "zh"]) {
    const path = lang === "zh" ? "/zh/plugins" : "/plugins";
    const other = lang === "zh" ? "/plugins" : "/zh/plugins";
    const dir = new URL("." + path + "/", dist);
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
      catalog.plugins.map(({ name }) => path + "/" + name),
    );
    assert.equal(listing.includes('class="empty-plugins"'), !dirs.length);
    if (cards.length) {
      assert.match(listing, /id="plugin-kind"/);
      assert.match(listing, /id="plugin-category"/);
    }
    for (const [i, [, href]] of cards.entries()) {
      assert.ok(href.startsWith(path + "/"));
      const page = await readFile(
        new URL("." + href + "/index.html", dist),
        "utf8",
      );
      const { kind, name, sdk, categories } = catalog.plugins[i];
      assert.ok(["service", "library"].includes(kind));
      const library = kind === "library";
      const label = library
        ? lang === "zh"
          ? "Rust 库"
          : "Rust library"
        : lang === "zh"
          ? "平台插件"
          : "Platform plugin";
      assert.ok(listing.includes('data-kind="' + kind + '"'));
      assert.ok(listing.includes(label));
      assert.ok(page.includes(label));
      assert.ok(page.includes("maui add " + name));
      assert.equal(
        page.includes("<dt>" + (library ? "maui" : "maui_plugin") + "</dt>"),
        !!sdk,
      );
      for (const category of categories) {
        assert.ok(listing.includes('value="' + category + '"'));
        assert.ok(
          page.includes(
            'href="' + path + "?category=" + encodeURIComponent(category) + '"',
          ),
        );
      }
      assert.ok(
        page.includes("extensions#" + (library ? "libraries" : "services")),
      );
      if (library)
        assert.doesNotMatch(
          page,
          /<dt>maui_plugin<\/dt>|extensions\/#services/,
        );
      assert.match(page, /data-pagefind-filter="section:plugins"/);
      assert.ok(
        page.includes('href="' + other + href.slice(path.length) + '"'),
      );
      const { content, versions, downloadHistory } = await json(
        "plugin-data/packages/" + name + ".json",
      );
      const zh = lang === "zh";
      const aside = page.split('<aside class="package-facts"')[1];
      const trend = aside.match(
        /<section class="download-trend"[^>]*>(.*?)<\/section>/s,
      )?.[1];
      assert.ok(
        trend && aside.indexOf(trend) < aside.indexOf(zh ? "简介" : "About"),
      );
      assert.match(trend, zh ? /下载趋势/ : /Download trend/);
      const days = [
        ...trend.matchAll(
          /<time [^>]*datetime="([^"]+)"[^>]*>.*?<\/time>.*?<td[^>]*>([^<]+)<\/td>/gs,
        ),
      ];
      assert.equal(days.length, downloadHistory.daily.length);
      for (const [offset, [, date, count]] of days.reverse().entries()) {
        assert.equal(
          Date.parse(date),
          Date.parse(downloadHistory.start) + offset * 86400000,
        );
        assert.equal(
          Number(count.replaceAll(",", "")),
          downloadHistory.daily[offset],
        );
      }
      assert.ok(trend.includes('type="range"'));
      assert.ok(trend.includes('max="' + (days.length - 1) + '"'));
      assert.doesNotMatch(trend, /NaN|Infinity/);
      assert.ok(page.includes('id="tab-readme" href="' + href + '"'));
      assert.ok(page.includes('id="panel-readme"'));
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
          ? path + "/" + dep
          : "https://crates.io/crates/" + dep;
        assert.ok(page.includes('href="' + link + '"'));
      }
    }
    assert.equal(index.languages[lang].page_count, cards.length + 1);
  }
});
