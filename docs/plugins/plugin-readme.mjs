import { fromMarkdown } from "mdast-util-from-markdown";
import { gfm } from "micromark-extension-gfm";
import { gfmFromMarkdown } from "mdast-util-gfm";
import { toHast } from "mdast-util-to-hast";
import { toHtml } from "hast-util-to-html";

// Parse registry Markdown as data. No raw HTML, remote image loads or executable URLs.
export function pluginReadme(markdown) {
  const tree = fromMarkdown(markdown, {
    extensions: [gfm()],
    mdastExtensions: [gfmFromMarkdown()],
  });
  const html = toHast(tree);
  function clean(node) {
    if (node.type === "element") {
      if (node.tagName === "img") {
        return { type: "text", value: node.properties.alt || "" };
      }
      if (node.tagName === "a") {
        const href = node.properties.href;
        if (
          typeof href === "string" &&
          /^https:\/\//i.test(href) &&
          URL.canParse(href)
        ) {
          node.properties = { href, rel: ["nofollow", "ugc", "noreferrer"] };
        } else {
          node.tagName = "span";
          node.properties = {};
        }
      }
      if (node.tagName === "code") {
        const lang = node.properties.className?.[0]?.match(
          /^language-([\w+-]{1,32})$/,
        );
        if (lang) node.properties.dataLanguage = lang[1];
      }
      if (node.tagName === "h1") node.tagName = "h2";
    }
    if (node.children) node.children = node.children.map(clean);
    return node;
  }
  return toHtml(clean(html));
}
