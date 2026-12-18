import { readdir, readFile } from "node:fs/promises";
import { join } from "node:path";
import { nestedSources } from "@/lib/example-gallery.mjs";
import { examplesRoot } from "@/lib/maui-docs.mjs";

export async function examplePaths() {
  const files = await readdir(examplesRoot);
  const sources = [
    ...files.filter((file) => file.endsWith(".rs")),
    ...Object.values(nestedSources),
  ];
  return sources.map((file) => ({
    params: { path: file },
    props: { file },
  }));
}

export function exampleSource(file: string) {
  return readFile(join(examplesRoot, file), "utf8");
}
