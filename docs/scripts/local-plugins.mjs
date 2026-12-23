import sirv from "sirv";
import { request } from "node:http";

// Keep redirects on the current origin and preserve the query string.
export function redirectPage(req, res) {
  const { pathname, search } = new URL(req.url, "http://localhost");
  if (
    !/^\/(?:docs|zh|plugins|demos|examples|community|get-started)(?:\/[\w-]+)*\/$/.test(
      pathname,
    )
  )
    return false;
  res.writeHead(308, { Location: pathname.slice(0, -1) + search });
  res.end();
  return true;
}

// Mirror Caddy's same-origin route. Preview remains usable without the cache.
export function pluginApi(req, res) {
  if (!req.url?.startsWith("/plugin-api/")) return false;
  const upstream = request(
    { hostname: "127.0.0.1", port: 4381, method: req.method, path: req.url },
    (response) => {
      res.writeHead(response.statusCode, response.headers);
      response.pipe(res);
    },
  );
  upstream.setTimeout(8500, () => upstream.destroy());
  upstream.once("error", () => {
    if (!res.headersSent) res.writeHead(204);
    res.end();
  });
  upstream.end();
  return true;
}

// Only the development server combines the two sets of Astro routes.
export function localPlugins() {
  return {
    name: "maui-local-plugins",
    hooks: {
      "astro:config:setup"({ command, injectRoute }) {
        if (command !== "dev") return;
        for (const file of [
          "[...locale]/plugins/index.astro",
          "[...locale]/plugins/[name].astro",
          "plugin-data/catalog.json.ts",
          "plugin-data/packages/[name].json.ts",
        ]) {
          injectRoute({
            pattern: "/" + file.replace(/(\/index)?\.(astro|ts)$/, ""),
            entrypoint: "./plugins/pages/" + file,
          });
        }
      },
      "astro:server:setup"({ server }) {
        const docs = sirv("dist", { dev: true });
        const plugins = sirv("dist-plugins", { dev: true });
        server.middlewares.use((req, res, next) => {
          if (redirectPage(req, res) || pluginApi(req, res)) return;
          if (req.url?.startsWith("/pagefind/")) return docs(req, res, next);
          if (req.url?.startsWith("/plugin-search/"))
            return plugins(req, res, next);
          next();
        });
      },
    },
  };
}
