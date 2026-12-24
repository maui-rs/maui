import assert from "node:assert/strict";
import { readFile, stat } from "node:fs/promises";
import { test } from "node:test";

const root = new URL("../../", import.meta.url);
const repo = "https://github.com/maui-rs/maui";
const blob = repo + "/blob/main/";

test("the maui crate shares the English README and links to the root translation", async () => {
  const crate = new URL("crates/core/maui/", root);
  assert.equal(
    await readFile(new URL("README.md", crate), "utf8"),
    await readFile(new URL("README.md", root), "utf8"),
  );
  await assert.rejects(stat(new URL("README-ZH.md", crate)), {
    code: "ENOENT",
  });
});

test("supporting crates introduce their role in English and link to MAUI", async () => {
  const manifest = await readFile(new URL("Cargo.toml", root), "utf8");
  const members = Array.from(
    manifest.matchAll(/^\s*"(crates\/[^"]+|tools\/[^"]+)",\s*$/gm),
    (m) => m[1],
  );
  assert.ok(members.includes("crates/core/maui"));
  for (const dir of members) {
    if (dir === "crates/core/maui") continue;
    const readme = await readFile(new URL(dir + "/README.md", root), "utf8");
    assert.match(readme, /^# .+\n\n\S/, dir);
    assert.doesNotMatch(readme, /\p{Script=Han}|^\||^##|^```/mu, dir);
    const links = Array.from(readme.matchAll(/\]\(([^)]+)\)/g), (m) => m[1]);
    assert.deepEqual(links, [repo], dir);
    assert.ok(
      readme
        .trimEnd()
        .endsWith(
          `[Explore the MAUI project](${repo}): Multi-platform App UI for Rust`,
        ),
      dir,
    );
    await assert.rejects(stat(new URL(dir + "/README-ZH.md", root)), {
      code: "ENOENT",
    });
  }
});

test("README language switches use the repository home and Chinese file URLs", async () => {
  const pairs = [["docs/README.md", "docs/zh/README.md"]];
  for (const dir of [
    "",
    "crates/core/maui/examples",
    "crates/platforms/maui_platform_mp_wechat/examples/file-picker",
    "tools/maui_visual_tests/fonts/noto",
  ]) {
    const prefix = dir ? dir + "/" : "";
    pairs.push([prefix + "README.md", prefix + "README-ZH.md"]);
  }
  for (const [en, zh] of pairs) {
    for (const [file, label, target] of [
      [en, "简体中文", blob + zh],
      [zh, "English", repo],
    ]) {
      const text = await readFile(new URL(file, root), "utf8");
      assert.ok(text.includes(`[${label}](${target})`), file);
      for (const [, href] of text.matchAll(/\]\(([^)\s]+)\)/g)) {
        if (href.startsWith("#")) continue;
        assert.match(href, /^https:\/\//, file);
        assert.doesNotMatch(href, /\/(?=#|$)/, file);
        if (new URL(href).origin === "https://maui.rs") {
          const { pathname: path, hash } = new URL(href);
          const pathname = path === "/" ? path : path + "/";
          const locale = file === zh ? "zh/" : "";
          assert.ok(
            (pathname.startsWith("/docs/" + locale) &&
              (file === zh || !pathname.startsWith("/docs/zh/"))) ||
              pathname === "/" + locale + "examples/" ||
              (pathname === "/" + locale && hash === "#platforms"),
            file + " → " + href,
          );
          const page = new URL("docs/dist" + pathname + "index.html", root);
          const html = await readFile(page, "utf8");
          if (hash)
            assert.ok(html.includes('id="' + hash.slice(1) + '"'), href);
          continue;
        }
        if (!href.startsWith(repo + "/")) continue;
        if (href !== target) assert.ok(!href.startsWith(blob + "docs/"), href);
        const path = href
          .slice(repo.length + 1)
          .match(/^(blob|tree)\/main\/(.+)$/);
        assert.ok(path, file + " → " + href);
        const entry = await stat(new URL(path[2], root));
        assert.equal(entry.isFile(), path[1] === "blob", file + " → " + href);
      }
    }
  }
});
