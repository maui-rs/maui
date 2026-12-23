import type { Plugin } from "./plugins";

export function kindLabel(kind: Plugin["kind"], zh: boolean) {
  if (kind === "library") return zh ? "Rust 库" : "Rust library";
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
