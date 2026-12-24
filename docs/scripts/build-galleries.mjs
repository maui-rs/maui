import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { gzipSync } from "node:zlib";

const galleries = ["material_ui", "liquid_ui"];
const requested = process.argv.slice(2);
for (const name of requested.length ? requested : galleries) {
  if (!galleries.includes(name)) throw new Error("Unknown gallery " + name);
  const base = "/examples/" + name + "/";
  const output = new URL("../dist" + base, import.meta.url);

  execFileSync(
    "maui",
    [
      "build",
      "web",
      "--release",
      "--locked",
      "--base-href",
      base,
      "--output-dir",
      fileURLToPath(output),
    ],
    {
      cwd: new URL("../../../" + name + "/example/", import.meta.url),
      stdio: "inherit",
    },
  );

  const entry = readFileSync(new URL("index.html", output), "utf8");
  if (!entry.includes(`<base href="${base}">`) || entry.includes("<iframe")) {
    throw new Error("Expected standalone Web entry at " + base);
  }
  const wasm = readFileSync(new URL("maui_bg.wasm", output));
  if (!WebAssembly.validate(wasm)) {
    throw new Error("Invalid " + name + " WebAssembly module");
  }
  writeFileSync(
    new URL("maui_bg.wasm.gz", output),
    gzipSync(wasm, { level: 9 }),
  );
}
