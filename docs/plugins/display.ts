import platforms from "../scripts/plugin-platforms.json";
import type { Plugin } from "./plugins";

export { platforms };

export function kindLabel(kind: Plugin["kind"], zh: boolean) {
  if (kind === "library") return zh ? "库" : "Library";
  return zh ? "平台插件" : "Platform plugin";
}

export function packageKeywords({
  categories,
  keywords,
}: Pick<Plugin, "categories" | "keywords">) {
  return [...new Set([...categories, ...keywords])].filter(
    (word) => word.toLowerCase() !== "maui",
  );
}

export function catalogFilters(
  cards: (Pick<Plugin, "categories" | "keywords"> & { kind: string })[],
) {
  const kinds = (["library", "service"] as const).filter((kind) =>
    cards.some((card) => card.kind === kind),
  );
  const keywords = packageKeywords({
    categories: cards.flatMap((card) => card.categories).sort(),
    keywords: cards.flatMap((card) => card.keywords).sort(),
  });
  return { kinds, keywords };
}

export function keywordLinks(
  plugin: Pick<Plugin, "categories" | "keywords">,
  zh: boolean,
) {
  const base = zh ? "/zh/plugins" : "/plugins";
  return packageKeywords(plugin).map((label) => ({
    href: base + "?keyword=" + encodeURIComponent(label),
    label,
  }));
}

export function platformLabel(platform: string, zh: boolean) {
  if (zh && platform === "mp-wechat") return "微信小程序";
  return Object.hasOwn(platforms, platform)
    ? platforms[platform as keyof typeof platforms]
    : platform;
}

const platformIds = Object.keys(platforms);
type PlatformSupport = Pick<Plugin, "kind" | "platforms">;

function assumesAllPlatforms({ kind, platforms }: PlatformSupport) {
  return kind === "library" && platforms.length === 0;
}

export function supportedPlatforms(plugin: PlatformSupport) {
  return assumesAllPlatforms(plugin) ? platformIds : plugin.platforms;
}

export function packagePlatforms(plugin: PlatformSupport, zh: boolean) {
  const supported = supportedPlatforms(plugin);
  const base = zh ? "/zh/plugins" : "/plugins";
  const yes = zh ? "支持" : "Supported";
  const no = zh ? "不支持" : "Unsupported";
  const assumed = zh
    ? "未声明平台，默认支持"
    : "Assumed supported, no platforms specified";
  const support = assumesAllPlatforms(plugin) ? assumed : yes;
  return platformIds.map((id) => {
    const label = platformLabel(id, zh);
    const enabled = supported.includes(id);
    return {
      id,
      label,
      href: enabled ? base + "?platform=" + id : undefined,
      title: label + " · " + (enabled ? support : no),
    };
  });
}

export function rustRequirement(version: Plugin["rust"]) {
  return version && ">=" + version;
}

export function packageResources(plugin: Plugin, zh: boolean) {
  return [
    { label: zh ? "主页" : "Homepage", href: externalLink(plugin.homepage) },
    {
      label: zh ? "源代码" : "Repository",
      href: externalLink(plugin.repository),
    },
    {
      label: zh ? "API 文档" : "API documentation",
      href:
        externalLink(plugin.documentation) ??
        `https://docs.rs/${plugin.name}/${plugin.version}/`,
    },
  ];
}

function externalLink(value: string | null) {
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

export function trendModel(
  { start, daily }: Plugin["downloadHistory"],
  zh: boolean,
) {
  const locale = zh ? "zh-CN" : "en";
  const number = new Intl.NumberFormat(locale);
  const shortDate = new Intl.DateTimeFormat(locale, {
    month: "short",
    day: "numeric",
    timeZone: "UTC",
  });
  const last = daily.length - 1;
  const peak = Math.max(1, ...daily);
  const total = daily.reduce((sum, count) => sum + count, 0);

  const points = daily.map((value, index) => {
    const date = new Date(Date.parse(start) + index * 86_400_000)
      .toISOString()
      .slice(0, 10);
    return {
      date,
      value,
      x: last ? (index / last) * 300 : 150,
      y: 76 - (value / peak) * 70,
    };
  });
  const line = points
    .map(({ x, y }) => x.toFixed(2) + "," + y.toFixed(2))
    .join(" ");
  const period = zh ? `近 ${daily.length} 天` : `Last ${daily.length} days`;
  const area = last
    ? "0,76 " + line + " 300,76"
    : `143,76 143,${points[0].y} 157,${points[0].y} 157,76`;
  return {
    points,
    line,
    area,
    last,
    total,
    number,
    period: last ? period : formatDate(start, zh),
    firstLabel: shortDate.format(new Date(start)),
    lastLabel: shortDate.format(new Date(points[last].date)),
  };
}
