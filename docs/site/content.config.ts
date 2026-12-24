import { createHash } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { join, resolve } from "node:path";
import { defineCollection } from "astro:content";
import { glob } from "astro/loaders";
import { z } from "astro/zod";
import {
  chapterId,
  chaptersDirectory,
  examplesRoot,
} from "./lib/maui-docs.mjs";

const chapters = glob({
  base: chaptersDirectory,
  pattern: [
    "src/**/*.md",
    "zh/**/*.md",
    "!**/SUMMARY.md",
    "!zh/README.md",
    "!zh/AGENTS.md",
    "!zh/feature-process.md",
  ],
  generateId: ({ entry }) => chapterId(entry),
});

const mauiDocs = defineCollection({
  loader: {
    name: chapters.name,
    async load(context) {
      // Include external Markdown inputs in Astro's rendered chapter cache key.
      const examples = await readdir(examplesRoot, { recursive: true });
      const hash = createHash("sha256");
      for (const transform of [
        "maui-docs.mjs",
        "example-gallery.mjs",
        "rehype-heading-permalinks.mjs",
      ]) {
        hash.update(await readFile(resolve("site/lib", transform)));
      }
      for (const example of examples
        .filter((path) => path.endsWith(".rs"))
        .sort()) {
        const source = await readFile(join(examplesRoot, example), "utf8");
        hash.update(JSON.stringify([example, source]));
      }
      const inputsDigest = hash.digest("hex");
      await chapters.load({
        ...context,
        generateDigest: (content) =>
          context.generateDigest({ inputsDigest, content }),
      });
    },
  },
  schema: z.object({
    title: z.string().min(1),
    description: z.string().min(1),
  }),
});

export const collections = { mauiDocs };
