import sirv from "sirv";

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
          if (req.url?.startsWith("/pagefind/")) return docs(req, res, next);
          if (req.url?.startsWith("/plugin-search/"))
            return plugins(req, res, next);
          next();
        });
      },
    },
  };
}
