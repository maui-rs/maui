import { rehypeHeadingIds, unified } from "@astrojs/markdown-remark";
import { defineConfig, passthroughImageService } from "astro/config";
import { localPlugins } from "./scripts/local-plugins.mjs";
import { remarkMauiDocs } from "./site/lib/maui-docs.mjs";
import { rehypeHeadingPermalinks } from "./site/lib/rehype-heading-permalinks.mjs";

export default defineConfig({
  srcDir: "./site",
  trailingSlash: "never",
  site: new URL(process.env.MAUI_SITE_URL || "http://localhost:4321").origin,
  devToolbar: { enabled: false },
  integrations: [localPlugins()],
  image: { service: passthroughImageService() },
  markdown: {
    syntaxHighlight: "shiki",
    shikiConfig: {
      themes: { light: "github-light", dark: "github-dark" },
      defaultColor: false,
    },
    processor: unified({
      remarkPlugins: [remarkMauiDocs],
      rehypePlugins: [rehypeHeadingIds, rehypeHeadingPermalinks],
    }),
  },
});
