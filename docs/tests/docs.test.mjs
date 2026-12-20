import assert from "node:assert/strict";
import { readFile, readdir } from "node:fs/promises";
import { test } from "node:test";

import { checkHeader } from "./header.mjs";

test("builds the bilingual MAUI book with working chapter links, anchors, snippets and images", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const pages = new Map();

  async function page(href) {
    if (!pages.has(href)) {
      pages.set(
        href,
        await readFile(new URL(`.${href}index.html`, dist), "utf8"),
      );
    }
    return pages.get(href);
  }

  const index = await page("/docs/");
  const chapters = async (folder) =>
    (
      await readdir(new URL(`../../docs/${folder}/`, import.meta.url), {
        recursive: true,
      })
    )
      .filter(
        (file) =>
          file.endsWith(".md") &&
          !["README.md", "feature-process.md", "AGENTS.md"].includes(file),
      )
      .sort();
  const english = await chapters("src");
  assert.deepEqual(await chapters("zh"), english);
  const chinese = await page("/docs/zh/");
  const headingIds = (html) =>
    Array.from(html.matchAll(/<h[23] id="([^"]+)"/g), ([, id]) => id);
  for (const file of english) {
    if (file === "SUMMARY.md") continue;
    const slug = file === "quick-start.md" ? "" : file.slice(0, -3) + "/";
    const en = "/docs/" + slug;
    const zh = "/docs/zh/" + slug;
    assert.deepEqual(
      headingIds(await page(en)),
      headingIds(await page(zh)),
      slug,
    );
    assert.ok(index.includes(`href="${en}"`), en);
    assert.ok(chinese.includes(`href="${zh}"`), zh);
    for (const [href, alternate, lang] of [
      [en, zh, "en"],
      [zh, en, "zh"],
    ]) {
      const html = await page(href);
      assert.doesNotMatch(
        html,
        /synced-rev|fork-rev|unconfigure_surface|set_text\.bin/,
        href,
      );
      if (slug === "ffi/") {
        assert.ok(
          html.includes(
            'href="https://github.com/maui-rs/maui/blob/main/crates/interop/maui_ffi/include/maui.h"',
          ),
        );
      }
      assert.ok(html.includes(`<html lang="${lang}"`), href);
      checkHeader(html, href, alternate, lang);
      for (const [, link] of html.matchAll(/href="(\/docs\/[^"]*|#[^"]+)"/g)) {
        const [target, anchor] = link.split("#");
        assert.ok(!target.endsWith(".md"), href + " links to a raw chapter");
        const destination = await page(target || href);
        if (anchor)
          assert.ok(
            destination.includes(`id="${decodeURIComponent(anchor)}"`),
            `${href} → ${link}`,
          );
      }
    }
  }
  const entities = await page("/docs/concepts/entities/");
  assert.ok(
    /<h2 id="weak-entity"><a href="#weak-entity" class="heading-permalink">Break reference cycles with <code>WeakEntity<\/code><\/a><\/h2>/.test(
      entities,
    ),
    "the heading links to its existing custom anchor",
  );
  const code = entities
    .match(/<pre[\s\S]+?<\/pre>/)?.[0]
    .replace(/<[^>]+>/g, "");
  assert.ok(
    code?.includes("subscriber.count += event.increment * 2;"),
    "Entities renders the referenced Rust snippet",
  );
  assert.ok(
    /<h1 id="quick-start"><a[^>]*>Quick Start<\/a><\/h1>/.test(index),
    "Quick Start is the tutorial heading",
  );
  assert.ok(
    index.includes('id="create-a-project"'),
    "Quick Start starts the tutorial",
  );
  for (const url of ["/docs/", "/docs/zh/"]) {
    const article = (await page(url)).match(
      /<article[^>]*>([\s\S]*?)<\/article>/,
    )?.[1];
    const image = article?.match(/<img[^>]+src="(\/[^"]+)"/)?.[1];
    assert.equal(
      image,
      "/images/quick-start.png",
      url + " shows the counter in the article",
    );
    assert.ok((await readFile(new URL(`.${image}`, dist))).length > 0);
  }
  for (const href of ["/get-started/", "/docs/quick-start/"]) {
    assert.match(
      await page(href),
      /<meta[^>]+http-equiv="refresh"[^>]+url=\/docs\//i,
    );
  }
});

test("lists the introductory pages under Getting Started", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const links = ["/docs/introduction/", "/docs/community/"];
  const chapter = await readFile(new URL("docs/index.html", dist), "utf8");
  const gettingStarted = chapter.match(
    /Getting Started\s*<\/p>\s*<ul[^>]*>(.*?)<\/ul>/s,
  )?.[1];
  assert.ok(gettingStarted, "Getting Started has a chapter list");
  assert.doesNotMatch(chapter, /<nav aria-label="Docs guides"/);

  for (const href of links) {
    assert.ok(
      gettingStarted.includes(`href="${href}"`),
      `Getting Started links to ${href}`,
    );
    const html = await readFile(new URL(`.${href}index.html`, dist), "utf8");
    assert.ok(html.includes(`href="${href}" aria-current="page"`));
    assert.match(html, /<nav aria-label="Chapters"/);
    assert.match(html, /<dialog[^>]+aria-labelledby="docs-search-title"/);
    assert.doesNotMatch(html, /<nav aria-label="Site"/);
  }
});

test("keeps the filterable example catalog and docs in one gallery", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const html = await readFile(
    new URL("docs/examples/index.html", dist),
    "utf8",
  );
  assert.ok(html.includes('type="search"') && html.includes("Search examples"));
  assert.match(html, /<title>Code Examples — MAUI<\/title>/);
  const translated = await readFile(
    new URL("docs/zh/examples/index.html", dist),
    "utf8",
  );
  assert.match(translated, /<title>示例代码 — MAUI<\/title>/);
  for (const gallery of [html, translated]) {
    assert.match(gallery, /<dialog[^>]*id="example-source"/);
    assert.match(gallery, /class="source-body"/);
    assert.match(
      gallery,
      /<h2 id="framework-examples">.*?<\/h2>\s*<h3 id="layout-and-text">/,
    );
  }
  assert.ok(html.includes('id="browser-gallery"'));
  assert.ok(html.includes('id="drawing"') && html.includes('id="windows"'));
  assert.equal((html.match(/data-example="hello_world"/g) ?? []).length, 1);
  const sourceLinks = [
    ...html.matchAll(/href="(\/examples\/[^"]+\.rs\.txt)"/g),
  ];
  assert.equal(sourceLinks.length, html.match(/data-example="/g)?.length);
  for (const [, link] of sourceLinks) {
    const highlighted = JSON.parse(
      await readFile(
        new URL("." + link.replace(/\.txt$/, ".json"), dist),
        "utf8",
      ),
    );
    assert.match(highlighted.html, /^<pre[^>]*shiki/);
    assert.equal(
      await readFile(new URL(`.${link}`, dist), "utf8"),
      await readFile(
        new URL(`../../crates/core/maui${link.slice(0, -4)}`, import.meta.url),
        "utf8",
      ),
      link,
    );
  }
  assert.ok(html.includes('href="/docs/patterns/"'));
  const old = await readFile(new URL("examples/index.html", dist), "utf8");
  assert.match(
    old,
    /<meta[^>]+http-equiv="refresh"[^>]+url=\/docs\/examples\//i,
  );
});

test("indexes both guide languages without including plugin files", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const chapter = await readFile(new URL("docs/index.html", dist), "utf8");
  const homepage = await readFile(new URL("index.html", dist), "utf8");
  assert.match(chapter, /<dialog[^>]+aria-labelledby="docs-search-title"/);
  assert.match(chapter, /<article[^>]+data-pagefind-body/);
  assert.match(homepage, /docs-search-title/);
  assert.doesNotMatch(homepage, /data-pagefind-body/);
  const index = JSON.parse(
    await readFile(new URL("pagefind/pagefind-entry.json", dist), "utf8"),
  );
  assert.ok(index.languages.zh?.page_count > 0);
  const docs = new URL("docs/", dist);
  const pages = await readdir(docs, { recursive: true });
  const rendered = await Promise.all(
    pages
      .filter((path) => path.endsWith("index.html"))
      .map((path) => readFile(new URL(path, docs), "utf8")),
  );
  const community = await readFile(
    new URL("docs/community/index.html", dist),
    "utf8",
  );
  assert.match(community, /<article[^>]+data-pagefind-body/);
  assert.match(
    community,
    /<h2 id="report"><a href="#report" class="heading-permalink">Report a problem<\/a><\/h2>/,
  );
  const guides = rendered.filter((html) =>
    /<article[^>]+data-pagefind-body/.test(html),
  );
  for (const path of [
    "plugins",
    "zh/plugins",
    "plugin-data",
    "plugin-search",
    "plugin-assets",
  ]) {
    await assert.rejects(readdir(new URL(path, dist)), { code: "ENOENT" });
  }
  for (const lang of ["en", "zh"]) {
    assert.equal(
      index.languages[lang].page_count,
      guides.filter((html) => html.includes('<html lang="' + lang + '"'))
        .length,
    );
  }
});

test("shares one social card with page-specific metadata across the docs", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const docs = await readdir(new URL("docs/", dist), { recursive: true });
  const paths = [
    "index.html",
    "zh/index.html",
    ...docs
      .filter((path) => path.endsWith("index.html"))
      .map((path) => `docs/${path}`),
  ];
  const origin = new URL(process.env.MAUI_SITE_URL || "http://localhost:4321")
    .origin;
  const image = `${origin}/og.png`;
  const png = await readFile(new URL("og.png", dist));
  assert.deepEqual(
    [png.readUInt32BE(16), png.readUInt32BE(20)],
    [1200, 630],
    "the published image matches the advertised dimensions",
  );

  for (const path of paths) {
    const html = await readFile(new URL(path, dist), "utf8");
    if (/<meta[^>]+http-equiv="refresh"/i.test(html)) continue;
    const head = html.split("</head>", 1)[0];
    const meta = new Map(
      Array.from(
        head.matchAll(/<meta (?:name|property)="([^"]+)" content="([^"]*)"/g),
        ([, name, content]) => [name, content],
      ),
    );
    const title = head.match(/<title>(.*?)<\/title>/)?.[1];
    const description = meta.get("description");
    assert.ok(title && description, `${path} has a title and description`);
    assert.equal(meta.get("og:title"), title, path);
    assert.equal(meta.get("og:description"), description, path);
    assert.equal(
      meta.get("og:url"),
      `${origin}/${path.replace(/index\.html$/, "")}`,
      path,
    );
    assert.equal(meta.get("og:image"), image, path);
    assert.equal(meta.get("og:image:width"), "1200", path);
    assert.equal(meta.get("og:image:height"), "630", path);
    assert.equal(meta.get("twitter:card"), "summary_large_image", path);
    assert.equal(meta.get("twitter:image"), image, path);
  }
});

test("the public site does not export Markdown chapters", async () => {
  const dist = new URL("../dist/", import.meta.url);
  const files = await readdir(dist, { recursive: true });
  assert.deepEqual(
    files.filter((path) => path.endsWith(".md") || path === "_headers"),
    [],
  );
  for (const entry of files.filter(
    (path) => path.startsWith("docs/") && path.endsWith("index.html"),
  )) {
    const html = await readFile(new URL(entry, dist), "utf8");
    assert.doesNotMatch(
      html,
      /class="source"|>\s*Markdown\s*<|href="\/docs[^"]*\.md"/,
    );
  }
});

test("both homepages link to local MAUI content and usable templates", async () => {
  const dist = new URL("../dist/", import.meta.url);
  for (const [lang, url, other, book] of [
    ["en", "index.html", "/zh/", "/docs/"],
    ["zh", "zh/index.html", "/", "/docs/zh/"],
  ]) {
    const html = await readFile(new URL(url, dist), "utf8");
    assert.ok(html.includes(`<html lang="${lang}"`));
    checkHeader(html, lang === "en" ? "/" : "/zh/", other, lang);
    assert.ok(html.includes(`href="${book}"`));
    assert.match(html, /<title>MAUI /);
    assert.doesNotMatch(html, /class="version"/);
    assert.match(
      html,
      /<footer[^>]*>\s*<span lang="en">Multi-platform App UI for Rust<\/span>/,
    );
    assert.doesNotMatch(html, /--path crates\/tooling\/maui_cli/);
    assert.ok(html.includes(`href="${book}#create-a-project"`));
    assert.match(html, /cargo install maui_cli/);
    assert.match(html, /maui create hello_maui/);
    assert.match(html, /maui create -t plugin device_info/);
    assert.match(html, /API 22\+/);
    for (const [, link] of html.matchAll(/href="(\/docs\/[^"]*)"/g)) {
      const [target, anchor] = link.split("#");
      const page = await readFile(
        new URL(`.${target}index.html`, dist),
        "utf8",
      );
      assert.match(page, /<title>.+ — MAUI<\/title>/);
      if (anchor) assert.ok(page.includes(`id="${anchor}"`), link);
    }
  }
});

test("platform tables share guides and minimum versions, with graphics requirements on the website", async () => {
  const dist = new URL("../dist/", import.meta.url);
  for (const locale of ["", "zh/"]) {
    const home = await readFile(new URL(`${locale}index.html`, dist), "utf8");
    const platforms = home.match(
      /<section id="platforms"[\s\S]*?<\/section>/,
    )?.[0];
    assert.ok(platforms);
    assert.doesNotMatch(platforms, /\bCI\b|wgpu|AppKit|Win32/);
    const zh = locale === "zh/";
    assert.doesNotMatch(
      platforms,
      /桌面应用|示例|Desktop app|Experimental app|WebAssembly|arm64|原生窗口接入|Chat file picker/,
    );
    const readme = await readFile(
      new URL(zh ? "../../README-ZH.md" : "../../README.md", import.meta.url),
      "utf8",
    );
    assert.doesNotMatch(readme, /\]\(https?:\/\/[^)\s]+\/\)/);
    const anyVersion = zh ? "不限" : "Any";
    const requirements = {
      macos: ["12.0+", "Metal"],
      windows: ["10+", "Direct3D"],
      linux: [anyVersion, "X11 / Wayland"],
      freebsd: [anyVersion, "X11 / Wayland"],
      web: [anyVersion, "WebGPU / WebGL"],
      ios: ["15.0+", "Metal"],
      tvos: ["15.0+", "Metal"],
      watchos: ["26.0+", "Core Graphics"],
      android: ["API 21+", "Vulkan / OpenGL ES"],
      harmonyos: ["API 22+", "Vulkan / OpenGL ES"],
      "harmonyos#wearable": ["API 20+", "Vulkan / OpenGL ES"],
      "mp-wechat": [
        zh ? "基础库 3.7.1+" : "Base library 3.7.1+",
        "WebGL / Canvas 2D",
      ],
    };
    // Multiple devices can share a guide. Verify every row in both renderings.
    const groups = [
      [
        null,
        [
          ["windows", "Windows"],
          ["linux", "Linux"],
          ["freebsd", "FreeBSD"],
          ["android", "Android"],
          ["web", zh ? "浏览器" : "Web"],
        ],
      ],
      [
        "Apple",
        [
          ["macos", "macOS"],
          ["ios", "iOS"],
          ["ios", "iPadOS"],
          ["tvos", "tvOS"],
          ["watchos", "watchOS"],
        ],
      ],
      [
        "HarmonyOS",
        [
          ["harmonyos", zh ? "手机" : "Phone"],
          ["harmonyos", zh ? "平板" : "Tablet"],
          ["harmonyos", zh ? "电脑" : "PC"],
          ["harmonyos#wearable", zh ? "智能手表" : "Smartwatch"],
        ],
      ],
      [
        zh ? "小程序" : "Mini Programs",
        [["mp-wechat", zh ? "微信" : "WeChat"]],
      ],
    ];
    const readmeTable = readme.match(/<table>.*?<\/table>/s)?.[0];
    assert.ok(readmeTable);
    assert.doesNotMatch(readmeTable, /<(?:th|td)\b(?![^>]*align="center")/);
    for (const [table, origin] of [
      [platforms, ""],
      [readmeTable, "https://maui.rs"],
    ]) {
      const headers = Array.from(
        table.matchAll(/<th scope="col"[^>]*>(.*?)<\/th>/gs),
        (m) => m[1].trim(),
      );
      assert.match(table, /<thead>\s*<tr>\s*<th scope="col" colspan="2"/);
      const expectedHeaders = zh
        ? ["设备 / 平台", "最低系统版本"]
        : ["Device / Platform", "Minimum OS version"];
      if (!origin)
        expectedHeaders.push(zh ? "图形要求" : "Graphics requirements");
      assert.deepEqual(headers, expectedHeaders);
      const bodies = Array.from(
        table.matchAll(/<tbody>(.*?)<\/tbody>/gs),
        (m) => m[1],
      );
      assert.equal(bodies.length, groups.length);
      for (const [index, [category, devices]] of groups.entries()) {
        const body = bodies[index];
        const labels = Array.from(
          body.matchAll(
            /<th scope="rowgroup" rowspan="(\d+)"[^>]*>(.*?)<\/th>/gs,
          ),
          ([, span, label]) => [Number(span), label.trim()],
        );
        assert.deepEqual(labels, category ? [[devices.length, category]] : []);
        const rows = Array.from(
          body.matchAll(/<tr>(.*?)<\/tr>/gs),
          (m) => m[1],
        );
        assert.equal(rows.length, devices.length);
        for (const [i, [id, label]] of devices.entries()) {
          const row = rows[i];
          assert.equal(
            /<th scope="row" colspan="2"/.test(row),
            !category,
            label,
          );
          const path = origin ? id : id.replace(/(?=#|$)/, "/");
          const link = row.match(/<a href="([^"]+)">(.*?)<\/a>/s);
          assert.equal(
            link?.[1],
            `${origin}/docs/${locale}platforms/${path}`,
            label,
          );
          assert.equal(link[2].replace(/<[^>]+>/g, "").trim(), label);
          const cells = Array.from(
            row.matchAll(/<td\b[^>]*>(.*?)<\/td>/gs),
            (m) => m[1].trim(),
          );
          const [version, extra] = requirements[id];
          assert.deepEqual(cells, origin ? [version] : [version, extra], label);
        }
      }
    }
    for (const [id, [version, requirement]] of Object.entries(requirements)) {
      const [slug] = id.split("#");
      const url = `/docs/${locale}platforms/${slug}/`;
      const guide = await readFile(new URL(`.${url}index.html`, dist), "utf8");
      const article = guide.match(/<article[^>]*>([\s\S]*?)<\/article>/)?.[1];
      const baseline =
        version === anyVersion ? requirement.split(" / ")[0] : version;
      assert.ok(
        article
          ?.toLowerCase()
          .includes(baseline.replace(/\+$/, "").toLowerCase()),
        url,
      );
      if (id === "ios") assert.match(article, /iPadOS/);
      if (id === "tvos" || id === "watchos") {
        assert.ok(article.includes(requirement), url);
        assert.match(article, id === "tvos" ? /Apple TV/ : /Apple Watch/);
      }
      if (id === "harmonyos") {
        assert.match(article, /2in1/);
        assert.match(article, /PC/);
      }
      if (id === "harmonyos#wearable") {
        assert.match(article, /id="wearable"/);
        assert.match(article, /--wearable/);
      }
      if (id === "android" || slug === "harmonyos") {
        assert.match(article, /arm64/);
        assert.match(article, /Vulkan/);
        assert.match(article, /OpenGL ES/);
      }
      if (id === "mp-wechat") {
        assert.match(article, /WXML/);
        assert.match(article, /WebGL 2/);
        for (const API of [
          "app.wasm.br",
          "Render",
          "uniform_list",
          "WebGL 1",
          "Canvas 2D",
          "host.route()",
          "host.navigate",
          "subPackages",
        ]) {
          assert(article.includes(API), API);
        }
        assert.match(article, /maui::prelude/);
        assert.match(article, /WXWebAssembly/);
        assert.match(article, /wasm32-wasip1/);
        assert.match(article, /src\/ui\.rs/);
        assert.doesNotMatch(article, /Vulkan|OpenGL ES/);
      }
    }
    const ios = `/docs/${locale}platforms/ios/`;
    const legacy = await readFile(
      new URL(`docs/${locale}platforms/ipados/index.html`, dist),
      "utf8",
    );
    assert.ok(legacy.includes(`url=${ios}`));
    const nav = await readFile(
      new URL(`docs/${locale}index.html`, dist),
      "utf8",
    );
    assert.ok(nav.includes(`href="${ios}"`));
    assert.doesNotMatch(nav, /platforms\/ipados\//);
    const plugins = await readFile(
      new URL(`docs/${locale}extensions/index.html`, dist),
      "utf8",
    );
    assert.match(
      plugins.replace(/<[^>]+>/g, ""),
      /maui create (?:--template|-t) plugin device_info/,
    );
    assert.match(plugins, /operating_system/);
  }
});

test("guide readers can build with MAUI without running repository scripts", async () => {
  for (const locale of ["", "zh/"]) {
    for (const path of [
      "platforms/ios/",
      "platforms/tvos/",
      "platforms/watchos/",
      "platforms/android/",
      "platforms/harmonyos/",
      "platforms/mp-wechat/",
      "platforms/web/",
      "extensions/",
    ]) {
      const text = await renderedGuide(locale, path);
      assert.doesNotMatch(
        text,
        /script\/sync-lockfile|build-simulator\.sh|rustup target add/,
      );
      if (path === "platforms/ios/") assert.match(text, /maui build ios/);
      if (path === "platforms/tvos/") assert.match(text, /maui build tvos/);
      if (path === "platforms/watchos/")
        assert.match(text, /maui build watchos/);
      if (path === "platforms/harmonyos/")
        assert.match(text, /maui build ohos --wearable/);
    }
    const quickStart = await renderedGuide(locale, "");
    assert.match(quickStart, /maui build --release/);
    assert.match(quickStart, /cargo install maui_cli/);
  }
});

async function renderedGuide(locale, path) {
  const html = await readFile(
    new URL(`../dist/docs/${locale}${path}index.html`, import.meta.url),
    "utf8",
  );
  const article = html.match(/<article[^>]*>([\s\S]*?)<\/article>/)?.[1];
  assert.ok(article, locale + path);
  return article.replace(/<[^>]*>/g, "");
}

test("platform plugins and foreign UI have separate guides for both locales", async () => {
  for (const locale of ["", "zh/"]) {
    const plugins = await renderedGuide(locale, "extensions/");
    assert.match(plugins, /maui plugins --platform/);
    assert.match(plugins, /--native/);
    assert.doesNotMatch(plugins, /device_info::register/);
    assert.match(plugins, /maui_services/);
    const ffi = await renderedGuide(locale, "ffi/");
    for (const symbol of [
      "maui_window_create",
      "maui_submit",
      "maui_wait_event",
      "maui_window_destroy",
    ]) {
      assert.ok(ffi.includes(symbol));
    }
  }
});

test("quick starts use the published CLI in both languages", async () => {
  for (const path of [
    "README.md",
    "README-ZH.md",
    "docs/src/quick-start.md",
    "docs/zh/quick-start.md",
  ]) {
    const doc = await readFile(
      new URL("../../" + path, import.meta.url),
      "utf8",
    );
    assert.match(doc, /cargo install maui_cli(?:\x60|\n)/, path);
    assert.doesNotMatch(
      doc,
      /rustup target add|cargo install .*--(?:path|locked)|预览版|尚未发布|not yet (?:published )?on crates\.io|MAUI_SDK/i,
      path,
    );
  }
});
