import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

export interface Plugin {
  kind: "ui" | "service";
  name: string;
  version: string;
  published: string;
  description: string;
  downloads: number;
  platforms: string[];
  sdk: string;
  implements: string | null;
  providers: Record<string, string>;
  keywords: string[];
  readme: string;
  publisher?: string | null;
  content?: {
    readmeZh?: string;
    changelog?: string;
    changelogZh?: string;
    dependencies: string[];
    example?: { path: string; source: string };
  };
  versions: {
    number: string;
    date: string;
    rust?: string | null;
    downloads?: number;
    yanked?: boolean;
  }[];
  license: string | null;
  rust: string | null;
  repository: string | null;
  documentation: string | null;
  homepage: string | null;
}

interface Catalog {
  updated: string | null;
  plugins: Plugin[];
}

const path = resolve(
  process.env.MAUI_PLUGIN_CATALOG || ".plugins/catalog.json",
);
if (
  (process.env.MAUI_PLUGIN_CATALOG || process.env.MAUI_REQUIRE_CATALOG) &&
  !existsSync(path)
)
  throw new Error("Missing plugin catalog. Run pnpm plugins:sync first.");
export const catalog: Catalog = existsSync(path)
  ? JSON.parse(readFileSync(path, "utf8"))
  : { updated: null, plugins: [] };

const names = new Set<string>();
for (const { name } of catalog.plugins) {
  if (!/^[a-zA-Z0-9_][a-zA-Z0-9_-]*$/.test(name) || names.has(name))
    throw new Error("Invalid or duplicate plugin name in catalog");
  names.add(name);
}

export function kindLabel(kind: Plugin["kind"], zh: boolean) {
  if (kind === "ui") return zh ? "UI 组件库" : "UI library";
  return zh ? "平台插件" : "Platform plugin";
}

export const platforms = {
  macos: "macOS",
  windows: "Windows",
  linux: "Linux",
  freebsd: "FreeBSD",
  ios: "iOS / iPadOS",
  tvos: "tvOS",
  watchos: "watchOS",
  android: "Android",
  ohos: "HarmonyOS",
  web: "Web",
  "mp-wechat": "WeChat Mini Program",
} as const;

export function platformLabel(platform: string, zh: boolean) {
  if (zh && platform === "mp-wechat") return "微信小程序";
  return Object.hasOwn(platforms, platform)
    ? platforms[platform as keyof typeof platforms]
    : platform;
}

export function externalLink(value: string | null) {
  if (!value || !URL.canParse(value)) return;
  const url = new URL(value);
  if (url.protocol === "https:" && !url.username && !url.password)
    return url.href;
}

export function formatDate(value: string, zh: boolean) {
  return new Intl.DateTimeFormat(zh ? "zh-CN" : "en", {
    dateStyle: "medium",
    timeZone: "UTC",
  }).format(new Date(value));
}

export function packageLink(name: string, zh: boolean) {
  return names.has(name)
    ? (zh ? "/zh/plugins/" : "/plugins/") + name + "/"
    : "https://crates.io/crates/" + encodeURIComponent(name);
}
