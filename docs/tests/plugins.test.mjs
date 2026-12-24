import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { test } from "node:test";

import { checkHeader } from "./header.mjs";

const targets = Object.keys(
  JSON.parse(
    await readFile(
      new URL("../scripts/plugin-platforms.json", import.meta.url),
      "utf8",
    ),
  ),
);

const dist = new URL("../dist-plugins/", import.meta.url);
const visibleKeyword = (value) => !/^maui$/i.test(value);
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
    const wechatLabel = lang === "zh" ? "微信小程序" : "WeChat";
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
    const cards = [...listing.matchAll(/class="plugin-name" href="([^"]+)"/g)];
    const cardTopics = [
      ...listing.matchAll(/<div class="package-topics">(.*?)<\/div>/gs),
    ];
    const attributes = [
      ...listing.matchAll(/<li data-kind="[^"]+"[^>]*>/g),
    ].map(([tag]) => tag);
    const dirs = (await readdir(dir, { withFileTypes: true })).filter((d) =>
      d.isDirectory(),
    );
    assert.equal(cards.length, dirs.length);
    assert.equal(cardTopics.length, cards.length);
    assert.deepEqual(
      cards.map(([, href]) => href),
      catalog.plugins.map(({ name }) => path + "/" + name),
    );
    assert.equal(listing.includes('class="empty-plugins"'), !dirs.length);
    if (cards.length) {
      // The directory must reserve its final layout before any module loads.
      assert.match(listing, /<details class="platform-filter" open>/);
      assert.match(listing, /<div class="plugin-controls">/);
      const { plugins } = catalog;
      const kinds = new Set(plugins.map((plugin) => plugin.kind));
      const keywords = new Set(
        plugins.flatMap((plugin) =>
          [...plugin.categories, ...plugin.keywords].filter(visibleKeyword),
        ),
      );
      for (const [name, values, hidden] of [
        ["kind", kinds, kinds.size < 2],
        ["keyword", keywords, plugins.length < 2 || !keywords.size],
      ]) {
        const select = listing
          .split(`id="plugin-${name}"`)[1]
          .split("</select>")[0];
        assert.equal(select.split(">")[0].includes(" hidden"), hidden);
        assert.deepEqual(
          new Set(
            [...select.matchAll(/<option value="([^"]+)"/g)].map(
              ([, value]) => value,
            ),
          ),
          values,
        );
      }
      assert.doesNotMatch(listing, /id="plugin-category"/);
      assert.doesNotMatch(
        listing,
        /id="plugin-platform"|catalog-toolbar|>\d+ plugins?<|共 \d+ 个插件|>Rust library<|>Rust 库</,
      );
      const options = listing
        .split('class="platform-options"')[1]
        .split("</div>")[0];
      assert.equal(
        options.match(/value="mp-wechat"[^>]*>([^<]*)<\/label>/)?.[1].trim(),
        wechatLabel,
      );
      assert.deepEqual(
        [
          ...options.matchAll(
            /<input type="checkbox" name="platform" value="([^"]+)"/g,
          ),
        ]
          .map(([, id]) => id)
          .sort(),
        [...targets].sort(),
      );
    }
    for (const [i, [, href]] of cards.entries()) {
      assert.ok(href.startsWith(path + "/"));
      const page = await readFile(
        new URL("." + href + "/index.html", dist),
        "utf8",
      );
      const summary = catalog.plugins[i];
      const { kind, name, sdk, categories, keywords, platforms, publisher } =
        summary;
      assert.ok(["service", "library"].includes(kind));
      const library = kind === "library";
      assert.ok(listing.includes('data-kind="' + kind + '"'));
      const header = page.match(
        /<header class="package-header"[^>]*>(.*?)<\/header>/s,
      )[1];
      assert.doesNotMatch(header, /plugin-tags|crates\.io\/users|data-stat/);
      assert.ok(page.includes("maui add " + name));
      assert.equal(
        page.includes("<dt>" + (library ? "MAUI" : "maui_plugin") + "</dt>"),
        !!sdk,
      );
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
      assert.doesNotMatch(
        page,
        /class="package-stats"|data-stat=|data-topic="platform"/,
      );
      const support = page.match(
        /<ul class="package-platforms"[^>]*>(.*?)<\/ul>/s,
      )[1];
      const entries = [
        ...support.matchAll(/<li data-platform="([^"]+)"(.*?)<\/li>/gs),
      ];
      assert.deepEqual(
        entries.map(([, id]) => id),
        targets,
      );
      const implicit = library && platforms.length === 0;
      const enabled = implicit ? targets : platforms;
      assert.ok(
        enabled.length > 0 && enabled.every((id) => targets.includes(id)),
      );
      for (const [, id, entry] of entries) {
        if (id === "mp-wechat") {
          assert.equal(
            entry.match(/<(?:a|span)\b[^>]*>([^<]*)</)?.[1].trim(),
            wechatLabel,
          );
          assert.ok(entry.includes(`title="${wechatLabel} · `));
        }
        const url = path + "?platform=" + id;
        assert.equal(
          entry.includes('href="' + url + '"'),
          enabled.includes(id),
        );
        if (!enabled.includes(id)) {
          assert.doesNotMatch(entry, /<a\b/);
          assert.match(entry, zh ? /不支持/ : /unsupported/);
        }
        assert.equal(
          entry.includes(zh ? "默认支持" : "Assumed supported"),
          implicit,
        );
      }
      assert.ok(page.indexOf("install-command") < page.indexOf(support));
      assert.ok(page.indexOf(support) < page.indexOf(aside));
      const resources = aside.match(
        /<ul class="package-links">(.*?)<\/ul>/s,
      )[1];
      assert.deepEqual(
        [...resources.matchAll(/<a\b[^>]*>([^<]+)<\/a>/g)].map(
          ([, label]) => label,
        ),
        zh
          ? ["主页", "源代码", "API 文档"]
          : ["Homepage", "Repository", "API documentation"],
      );
      const rust = aside.match(
        /<div data-rust[^>]*><dt>Rust<\/dt><dd>([^<]*)<\/dd>/,
      )[1];
      assert.equal(
        rust.replace("&gt;", ">"),
        summary.rust ? ">=" + summary.rust : "",
      );
      const requirement = aside.match(
        /<div data-sdk[^>]*><dt>[^<]*<\/dt><dd>([^<]*)<\/dd>/,
      )[1];
      assert.equal(
        requirement.replaceAll("&gt;", ">").replaceAll("&lt;", "<"),
        sdk ?? "",
      );
      assert.match(
        aside,
        /<div data-rust\b.*?<div data-sdk\b.*?<div data-license\b/s,
      );
      assert.doesNotMatch(aside, /<h2>(About|简介)<\/h2>/);
      assert.match(
        aside,
        /<p class="package-description"[^>]*>.*?<\/p>\s*<section class="package-publisher"/s,
      );
      assert.equal(
        aside.includes('class="package-description" hidden'),
        !summary.description,
      );
      assert.equal(
        aside.includes('class="package-publisher" hidden'),
        !publisher,
      );
      if (publisher) {
        assert.ok(aside.includes(zh ? ">发布者<" : ">Publisher<"));
        assert.ok(
          aside.includes(
            "https://crates.io/users/" + encodeURIComponent(publisher),
          ),
        );
      }
      assert.doesNotMatch(aside, /data-topic="category"|\?category=/);
      for (const [field, values] of Object.entries({
        categories,
        keywords,
        platforms: enabled,
      })) {
        const attribute =
          "data-" + field + (values.length ? `="${values.join(" ")}"` : "");
        assert.ok(attributes[i].includes(attribute + " "));
      }
      const merged = [...new Set([...categories, ...keywords])].filter(
        visibleKeyword,
      );
      const section = aside
        .split('data-topic="keyword"')[1]
        .split("</section>")[0];
      assert.equal(section.startsWith(" hidden"), !merged.length);
      assert.equal(
        cardTopics[i][1],
        section.match(/<div class="package-topics">(.*?)<\/div>/s)[1],
      );
      assert.deepEqual(
        [...section.matchAll(/href="([^"]+)"/g)].map(([, href]) => href),
        merged.map((value) => path + "?keyword=" + encodeURIComponent(value)),
      );
      assert.deepEqual(
        [...section.matchAll(/<a [^>]*>([^<]+)<\/a>/g)].map(([, text]) => text),
        merged,
      );
      const trend = aside.match(
        /<section class="download-trend"[^>]*>(.*?)<\/section>/s,
      )?.[1];
      assert.ok(
        trend &&
          aside.indexOf("package-publisher") < aside.indexOf(trend) &&
          aside.indexOf(trend) < aside.indexOf("package-requirements"),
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
          page.indexOf('class="package-content"'),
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
