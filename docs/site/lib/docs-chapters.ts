import { getCollection } from "astro:content";
import { chapterGroups } from "@/lib/docs-navigation";

export async function docsChapters() {
  const entries = await getCollection("mauiDocs");
  const byId = new Map(entries.map((entry) => [entry.id, entry]));
  return chapterGroups
    .flatMap((group) => group.chapters)
    .map(({ id }) => {
      const entry = byId.get(id);
      if (!entry)
        throw new Error(`MAUI SUMMARY.md lists a missing chapter: ${id}`);
      return entry;
    });
}
