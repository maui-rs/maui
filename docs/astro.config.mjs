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
  redirects: {
    "/community": "/docs/community",
    "/community/zh": "/docs/zh/community",
    "/examples/patterns": "/docs/patterns",
    "/examples/zh/patterns": "/docs/zh/patterns",
    "/get-started": { status: 301, destination: "/docs" },
    "/docs/platforms/ipados": "/docs/platforms/ios",
    "/docs/zh/platforms/ipados": "/docs/zh/platforms/ios",
    "/docs/quick-start": { status: 301, destination: "/docs" },
    "/examples": { status: 301, destination: "/docs/examples" },
  },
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
