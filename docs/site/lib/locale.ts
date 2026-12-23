export function pagePath(path: string) {
  return path.replace(/\/+$/, "") || "/";
}

export function isChinese(path: string) {
  return /^\/(?:docs\/)?zh(?:\/|$)/.test(path);
}

export function alternatePath(path: string) {
  const prefix = /^\/docs(?:\/|$)/.test(path) ? "/docs" : "";
  const route = path.slice(prefix.length);
  return pagePath(prefix + (isChinese(path) ? route.slice(3) : "/zh" + route));
}
