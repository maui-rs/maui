import { existsSync, readFileSync } from "node:fs";
import { resolve } from "node:path";

export interface Plugin {
  kind: "library" | "service";
  name: string;
  version: string;
  published: string;
  description: string;
  downloads: number;
  downloadHistory: { start: string; daily: number[] };
  platforms: string[];
  sdk: string | null;
  implements: string | null;
  providers: Record<string, string>;
  keywords: string[];
  categories: string[];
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
  schema: number | null;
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
  : { schema: null, updated: null, plugins: [] };

const names = new Set<string>();
for (const { name } of catalog.plugins) {
  if (!/^[a-zA-Z0-9_][a-zA-Z0-9_-]*$/.test(name) || names.has(name))
    throw new Error("Invalid or duplicate plugin name in catalog");
  names.add(name);
}

export {
  externalLink,
  formatDate,
  kindLabel,
  platformLabel,
  platforms,
} from "./display";

export function packageLink(name: string, zh: boolean) {
  return names.has(name)
    ? (zh ? "/zh/plugins/" : "/plugins/") + name + "/"
    : "https://crates.io/crates/" + encodeURIComponent(name);
}
