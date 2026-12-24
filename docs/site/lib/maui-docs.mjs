import { readFileSync, realpathSync } from "node:fs";
import { dirname, isAbsolute, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { formatExampleGallery } from "./example-gallery.mjs";

export const chaptersDirectory = new URL("../../", import.meta.url);
export const examplesRoot = resolve("../crates/core/maui/examples");
const chaptersRoot = fileURLToPath(chaptersDirectory);
const rustIncludePattern =
  /^([ \t]*)\{\{#include ([^\s:]+\.rs):(\d+):(\d+)\}\}[ \t]*$/gm;

const firstChapterId = "quick-start";

export function chapterId(path) {
  return path.replace(/^src\//, "").replace(/\.md$/, "");
}

export function chapterSegment(id) {
  if (id === firstChapterId) return undefined;
  return id === `zh/${firstChapterId}` ? "zh" : id;
}

export function isGallery(id) {
  return id === "examples" || id === "zh/examples";
}

export function chapterHref(id) {
  if (isGallery(id)) return `/${id}`;
  const segment = chapterSegment(id);
  return segment ? `/docs/${segment}` : "/docs";
}

export function parseSummary(markdown, prefix = "") {
  const groups = [{ title: "", chapters: [] }];
  for (const line of markdown.split(/\r?\n/)) {
    const group = /^# (.+)$/.exec(line);
    if (group && !["Summary", "目录"].includes(group[1])) {
      groups.push({ title: group[1], chapters: [] });
    }

    const chapter = /^(?:- )?\[([^\]]+)\]\(\.\/([^)]+\.md)\)$/.exec(line);
    if (chapter) {
      groups.at(-1).chapters.push({
        title: chapter[1],
        id: prefix + chapterId(chapter[2]),
      });
    }
  }
  return groups.filter((group) => group.chapters.length > 0);
}

function inside(root, path) {
  const difference = relative(root, path);
  return (
    difference !== ".." &&
    !difference.startsWith(`..${sep}`) &&
    !isAbsolute(difference)
  );
}

function resolveExamplePath(chapter, path) {
  const target = resolve(dirname(chapter), path);
  if (
    isAbsolute(path) ||
    !inside(examplesRoot, target) ||
    !inside(examplesRoot, realpathSync(target))
  ) {
    throw new Error(`MAUI snippet is outside the examples directory: ${path}`);
  }
  return target;
}

function expandRustIncludes(code, chapterPath) {
  return code.replace(rustIncludePattern, (_, indent, path, first, last) => {
    const target = resolveExamplePath(chapterPath, path);
    const lines = readFileSync(target, "utf8").split(/\r?\n/);
    const start = Number(first);
    const end = Number(last);
    if (start < 1 || end < start || end > lines.length) {
      throw new Error(`Invalid MAUI snippet range: ${path}:${first}:${last}`);
    }
    return lines
      .slice(start - 1, end)
      .map((line) => (line ? `${indent}${line}` : ""))
      .join("\n");
  });
}

function exampleHref(chapter, path) {
  const target = resolveExamplePath(chapter, path);
  return `/examples/${relative(examplesRoot, target).split(sep).join("/")}.txt`;
}

// Resolve heading anchors, links and example snippets in both editions.
export function remarkMauiDocs() {
  return (tree, file) => {
    if (!file.path || !inside(chaptersRoot, file.path)) return;

    tree.children = tree.children.filter((node) => {
      if (node.type !== "paragraph") return true;
      const label = node.children
        .map((c) => c.value ?? c.children?.[0]?.value ?? "")
        .join("");
      return label !== "English · 简体中文";
    });
    const pending = [tree];
    while (pending.length > 0) {
      const node = pending.pop();
      if (node.type === "heading") {
        const last = node.children.at(-1);
        const anchor =
          last?.type === "text" && /\s+\{#([\w-]+)\}$/.exec(last.value);
        if (anchor) {
          last.value = last.value.slice(0, anchor.index);
          node.data ??= {};
          node.data.hProperties = { ...node.data.hProperties, id: anchor[1] };
        }
      } else if (node.type === "image") {
        // Keep images relative in the repository and serve public assets from the site root.
        node.url = node.url.replace(/^(?:\.\.\/)+public\//, "/");
      } else if (node.type === "link" || node.type === "definition") {
        if (/^\.\.\/.*\.rs$/.test(node.url)) {
          node.url = exampleHref(file.path, node.url);
        }
        const link = /^((?!\/|[\w+.-]+:)[^#]+\.md)(#.*)?$/.exec(node.url);
        if (link) {
          const target = resolve(dirname(file.path), link[1]);
          if (inside(chaptersRoot, target)) {
            const id = chapterId(
              relative(chaptersRoot, target).split(sep).join("/"),
            );
            node.url = `${chapterHref(id)}${link[2] ?? ""}`;
          }
        }
      } else if (node.type === "code") {
        node.value = expandRustIncludes(node.value, file.path);
      }
      if (node.children) pending.push(...node.children);
    }

    if (
      ["src/examples.md", "zh/examples.md"].some(
        (name) => file.path === resolve(chaptersRoot, name),
      )
    ) {
      formatExampleGallery(tree);
    }
  };
}
