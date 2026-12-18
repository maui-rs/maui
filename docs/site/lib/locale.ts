export function isChinese(path: string) {
  return /^\/(?:docs\/)?zh(?:\/|$)/.test(path);
}

export function alternatePath(path: string) {
  const base = path.startsWith("/docs/") ? "/docs/" : "/";
  const suffix = path.slice(base.length);
  return base + (isChinese(path) ? suffix.slice(3) : "zh/" + suffix);
}
