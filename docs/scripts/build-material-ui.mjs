import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const base = "/examples/material_ui/";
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
    cwd: new URL("../../../material_ui/example/", import.meta.url),
    stdio: "inherit",
  },
);

if (!WebAssembly.validate(readFileSync(new URL("maui_bg.wasm", output)))) {
  throw new Error("Invalid Material UI WebAssembly module");
}
