import { enhanceCode } from "@/lib/code";
import { externalLink, kindLabel, platformLabel } from "./display";
import { optionalText, publication } from "./live";
import { pluginReadme } from "./plugin-readme.mjs";
import type { Plugin } from "./plugins";

// Update the article and its optional panels as one release.
export function updateRelease(
  root: HTMLElement,
  plugin: Plugin & { related?: string[] },
  zh: boolean,
) {
  const { content, version, name } = plugin;
  const readme = pluginReadme((zh && content?.readmeZh) || plugin.readme);
  const changelog = pluginReadme(
    (zh && content?.changelogZh) || content?.changelog || "",
  );
  const author = root.querySelector<HTMLAnchorElement>(".package-meta a")!;
  optionalText(author, plugin.publisher);
  author.href =
    "https://crates.io/users/" + encodeURIComponent(plugin.publisher || "");
  publication(root, plugin, zh);
  root.dataset.version = version;

  const install = root.querySelector("#panel-install")!;
  install.querySelector('pre[data-language="toml"] code')!.textContent =
    `[dependencies]\n${name} = "${version}"`;
  const panel = root.querySelector<HTMLElement>("#panel-readme")!;
  if (readme) panel.innerHTML = readme;
  else
    panel.textContent = zh
      ? "此包未提供 README。"
      : "This package has no README.";
  enhanceCode(panel);
  // Changelogs and examples can appear or disappear in a new release.
  for (const id of ["changelog", "example"]) {
    root.querySelector("#tab-" + id)?.remove();
    root.querySelector("#panel-" + id)?.remove();
  }
  function addPanel(id: string, title: string) {
    const link = document.createElement("a");
    link.id = "tab-" + id;
    link.href = "#" + id;
    link.textContent = title;
    root.querySelector("#tab-install")!.before(link);
    const section = document.createElement("section");
    section.id = id;
    section.className = "article-body package-panel";
    section.setAttribute("aria-labelledby", link.id);
    install.before(section);
    return section;
  }
  if (changelog) {
    const section = addPanel("changelog", zh ? "更新日志" : "Changelog");
    section.innerHTML = changelog;
    enhanceCode(section);
  }
  if (content?.example) {
    const section = addPanel("example", zh ? "示例" : "Example");
    const heading = document.createElement("h2");
    heading.textContent = content.example.path;
    const pre = document.createElement("pre");
    pre.dataset.language = "rust";
    const code = document.createElement("code");
    code.textContent = content.example.source;
    pre.append(code);
    section.append(heading, pre);
    enhanceCode(section);
  }
  const facts = root.querySelector<HTMLElement>(".package-facts")!;
  optionalText(facts.querySelector("p")!, plugin.description);
  facts.querySelector("[data-sdk] dt")!.textContent =
    plugin.kind === "library" ? "maui" : "maui_plugin";
  for (const [key, value] of [
    ["sdk", plugin.sdk],
    ["rust", plugin.rust && plugin.rust + "+"],
    ["license", plugin.license],
  ]) {
    const row = facts.querySelector<HTMLElement>("[data-" + key + "]")!;
    row.hidden = !value;
    row.querySelector("dd")!.textContent = value ?? "";
  }
  const urls = [
    externalLink(plugin.documentation) ?? `https://docs.rs/${name}/${version}/`,
    externalLink(plugin.repository),
    externalLink(plugin.homepage),
  ];
  const links = facts.querySelectorAll<HTMLAnchorElement>(".package-links a");
  urls.forEach((url, i) => {
    links[i].parentElement!.hidden = !url;
    if (url) links[i].href = url;
    else links[i].removeAttribute("href");
  });
  const library = plugin.kind === "library";
  const guide = install.querySelector<HTMLAnchorElement>("a")!;
  guide.hash = library ? "libraries" : "services";
  guide.textContent = library
    ? zh
      ? "使用 Rust 库"
      : "Use a Rust library"
    : zh
      ? "在 Rust 中调用插件"
      : "Use a plugin from Rust";

  const related = new Set(plugin.related);
  function packageLink(dep: string) {
    const link = document.createElement("a");
    link.href = related.has(dep)
      ? (zh ? "/zh/plugins/" : "/plugins/") + encodeURIComponent(dep) + "/"
      : "https://crates.io/crates/" + encodeURIComponent(dep);
    link.textContent = dep;
    return link;
  }
  const service = facts.querySelector<HTMLElement>("[data-implements]")!;
  service.hidden = !plugin.implements;
  if (plugin.implements)
    service
      .querySelector("dd")!
      .replaceChildren(packageLink(plugin.implements));

  const providers = Object.entries(plugin.providers);
  const platformSection = facts.querySelector<HTMLElement>("[data-providers]")!;
  platformSection.hidden = !providers.length;
  platformSection.querySelector("dl")!.replaceChildren(
    ...providers.map(([platform, dep]) => {
      const row = document.createElement("div");
      const dt = document.createElement("dt");
      dt.textContent = platformLabel(platform, zh);
      const dd = document.createElement("dd");
      dd.append(packageLink(dep));
      row.append(dt, dd);
      return row;
    }),
  );
  const deps = facts.querySelector(".package-dependencies")!;
  const packages = content?.dependencies ?? [];
  deps.parentElement!.hidden = !packages.length;
  deps.replaceChildren(
    ...packages.map((dep) => {
      const item = document.createElement("li");
      item.append(packageLink(dep));
      return item;
    }),
  );
  const tags = root.querySelector(".plugin-tags")!;
  const chip = (label: string) => {
    const span = document.createElement("span");
    span.textContent = label;
    return span;
  };
  tags.replaceChildren(
    chip(kindLabel(plugin.kind, zh)),
    ...plugin.platforms.map((id) => chip(platformLabel(id, zh))),
    ...plugin.categories.map((category) => {
      const link = document.createElement("a");
      link.href =
        (zh ? "/zh/plugins/" : "/plugins/") +
        "?category=" +
        encodeURIComponent(category);
      link.textContent = category;
      return link;
    }),
  );
}
