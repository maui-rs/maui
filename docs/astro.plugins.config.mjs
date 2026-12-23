import { defineConfig, passthroughImageService } from "astro/config";

// Keep all generated files outside the guide's routes, assets, and search index.
export default defineConfig({
  srcDir: "./plugins",
  trailingSlash: "never",
  publicDir: "./plugins/public",
  outDir: "./dist-plugins",
  cacheDir: "./node_modules/.astro-plugins",
  build: { assets: "plugin-assets" },
  site: new URL(process.env.MAUI_SITE_URL || "http://localhost:4321").origin,
  devToolbar: { enabled: false },
  image: { service: passthroughImageService() },
});
