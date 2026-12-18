import summary from "../../src/SUMMARY.md?raw";
import chineseSummary from "../../zh/SUMMARY.md?raw";
import { chapterHref, parseSummary } from "./maui-docs.mjs";

const english = parseSummary(summary);
const chinese = parseSummary(chineseSummary, "zh/");
export const chapterGroups = [...english, ...chinese];

export function docsNavigationGroups(zh: boolean) {
  return (zh ? chinese : english).map(({ title, chapters }) => ({
    title,
    links: chapters.map(({ id, title }) => ({
      href: chapterHref(id),
      label: title,
    })),
  }));
}
