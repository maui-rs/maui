import { execFileSync } from "node:child_process";
import { cpSync, readFileSync, rmSync, writeFileSync } from "node:fs";

const app = new URL("../../../material_ui/example/", import.meta.url);
const web = new URL("build/web/", app);
const base = "/examples/material_ui/";
const output = new URL("../dist" + base, import.meta.url);

execFileSync("maui", ["build", "web", "--release"], {
  cwd: app,
  stdio: "inherit",
});

// The public URL has no trailing slash. Keep relative imports and the favicon
// inside the gallery even when the browser treats material_ui as a file.
const html = readFileSync(new URL("index.html", web), "utf8");
const baseTag = `<base href="${base}">`;
const page = /<base\b/i.test(html)
  ? html.replace(/<base\b[^>]*>/i, baseTag)
  : html.replace(/<head\b[^>]*>/i, `$&\n  ${baseTag}`);
if (!page.includes(baseTag)) throw new Error("Missing gallery document head");
if (!WebAssembly.validate(readFileSync(new URL("maui_bg.wasm", web)))) {
  throw new Error("Invalid Material UI WebAssembly module");
}

rmSync(output, { recursive: true, force: true });
cpSync(web, output, { recursive: true });
writeFileSync(new URL("index.html", output), page);
