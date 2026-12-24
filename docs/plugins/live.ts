import type { Plugin } from "./plugins";
import { formatDate, keywordLinks, supportedPlatforms } from "./display";

type Card = Pick<
  Plugin,
  | "name"
  | "version"
  | "published"
  | "downloads"
  | "publisher"
  | "description"
  | "license"
  | "keywords"
  | "platforms"
  | "kind"
  | "categories"
>;

export async function loadUpdate<T>(path: string): Promise<T | undefined> {
  try {
    const response = await fetch("/plugin-api/" + path, {
      credentials: "omit",
      signal: AbortSignal.timeout(9000),
    });
    if (
      response.ok &&
      response.headers.get("content-type")?.includes("application/json")
    )
      return (await response.json()) as T;
  } catch {
    // The static site remains fully usable while offline.
  }
}

export function publication(root: Element, data: Card, zh: boolean) {
  root.querySelector(".package-title span")!.textContent = data.version;
  const time = root.querySelector("time")!;
  time.dateTime = data.published;
  time.textContent = formatDate(data.published, zh);
}

export function optionalText(element: HTMLElement, value?: string | null) {
  element.hidden = !value;
  element.textContent = value || "";
}

export function updateKeywords(root: Element, plugin: Card, zh: boolean) {
  const topics = root.querySelector(".package-topics")!;
  const links = keywordLinks(plugin, zh);
  topics.replaceChildren(
    ...links.map(({ href, label }) => {
      const link = document.createElement("a");
      link.href = href;
      link.textContent = label;
      return link;
    }),
  );
  return links.length;
}

export async function refreshCards(list: HTMLElement, onUpdate: () => void) {
  const cards = await loadUpdate<Card[]>("catalog.json");
  if (!cards?.length) return;
  const updates = new Map(cards.map((card) => [card.name, card]));
  const zh = document.documentElement.lang === "zh";
  const number = new Intl.NumberFormat(zh ? "zh-CN" : "en");
  for (const item of list.querySelectorAll("li")) {
    const card = updates.get(item.dataset.name!);
    if (!card) continue;
    item.dataset.downloads = String(card.downloads);
    item.dataset.published = card.published;
    if (
      item.querySelector(".package-title span")!.textContent !== card.version
    ) {
      item.dataset.kind = card.kind;
      item.dataset.categories = card.categories.join(" ");
      item.dataset.keywords = card.keywords.join(" ");
      item.dataset.platforms = supportedPlatforms(card).join(" ");
      updateKeywords(item, card, zh);
    }
    publication(item, card, zh);
    optionalText(item.querySelector("p")!, card.description);
    const [user, license] = item.querySelectorAll(".package-meta span");
    optionalText(user as HTMLElement, card.publisher);
    optionalText(license as HTMLElement, card.license);
    item.querySelector(".plugin-downloads strong")!.textContent = number.format(
      card.downloads,
    );
    if (!zh)
      item.querySelector(".plugin-downloads span")!.textContent =
        card.downloads === 1 ? "download" : "downloads";
  }
  onUpdate();
}
