import assert from "node:assert/strict";

export function checkHeader(html, path, alternate, lang) {
  // Navigation can be canceled if the browser has to wait for the CSS file to opt in.
  const head = html.split('rel="stylesheet"', 1)[0];
  assert.match(head, /<style>[^<]*@view-transition\s*\{\s*navigation:\s*auto/);
  assert.equal(
    html.includes('class="bar-inner reading-width"'),
    path === "/docs" || path.startsWith("/docs/"),
    path,
  );
  assert.doesNotMatch(
    html,
    /href="\/(?:docs|zh|plugins)\b[^"#?]*\/(?:[?#][^"]*)?"/,
  );
  const nav = html.match(/<nav class="primary"[^>]*>(.*?)<\/nav>/s)?.[1];
  assert.ok(nav, path);
  const examples = lang === "zh" ? "/zh/examples" : "/examples";
  assert.ok(nav.includes(`href="${examples}"`), path);
  assert.doesNotMatch(html, /(?:href|src)="\/docs\/(?:zh\/)?examples\b/, path);
  if (path === examples)
    assert.ok(nav.includes(`href="${examples}" aria-current="page"`));
  assert.equal((nav.match(/class="nav-indicator"/g) ?? []).length, 1, path);
  assert.deepEqual(
    [...nav.matchAll(/class="nav-label"[^>]*>([^<]+)</g)].map((m) => m[1]),
    lang === "zh"
      ? ["首页", "文档", "示例", "插件"]
      : ["Home", "Documentation", "Examples", "Plugins"],
  );
  assert.match(html, /data-scope="plugins"/);
  const picker = html.match(
    /<details id="language"[^>]*>(.*?)<\/details>/s,
  )?.[1];
  assert.ok(picker, path);
  assert.match(picker, /<summary[^>]*aria-label=/);
  const links = [...picker.matchAll(/<a\s[^>]*>/g)].map(([tag]) => tag);
  assert.equal(links.length, 2);
  for (const locale of ["en", "zh"]) {
    const link = links.find((tag) => tag.includes('hreflang="' + locale + '"'));
    const current = lang === locale;
    assert.ok(
      link?.includes('href="' + (current ? path : alternate) + '"'),
      path,
    );
    assert.equal(link.includes('aria-current="page"'), current, path);
  }
  assert.doesNotMatch(
    html,
    /鸿蒙|\/(?:installation|troubleshooting|reference|contributing)\//,
  );
  assert.match(html, /HarmonyOS/);
}
