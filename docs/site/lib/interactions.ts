import { enhanceCode } from "./code";
const root = document.documentElement;
const zh = root.lang === "zh";
const shine = matchMedia(
  "(hover: hover) and (prefers-reduced-motion: no-preference)",
);
if (shine.matches) {
  for (const item of document.querySelectorAll<HTMLElement>(
    ".topbar :is(.primary, .primary a, .tools .tool, .search-trigger), .action, .glass-control",
  )) {
    item.addEventListener("pointermove", (event) => {
      const rect = item.getBoundingClientRect();
      item.style.setProperty("--shine-x", `${event.clientX - rect.left}px`);
    });
    item.addEventListener("pointerleave", () =>
      item.style.removeProperty("--shine-x"),
    );
  }
}

const drawer = document.querySelector<HTMLDialogElement>("#drawer")!;
document
  .getElementById("open-menu")!
  .addEventListener("click", () => drawer.showModal());
drawer.addEventListener("click", (event) => {
  if (
    event.target === drawer ||
    (event.target instanceof Element && event.target.closest("a"))
  )
    drawer.close();
});
document.getElementById("theme")!.addEventListener("click", () => {
  const next = getComputedStyle(root).colorScheme === "dark" ? "light" : "dark";
  root.dataset.theme = next;
  try {
    localStorage.setItem("maui-theme", next);
  } catch {
    /* Private browsing. */
  }
});

const language = document.querySelector<HTMLDetailsElement>("#language")!;
const languageTrigger = language.querySelector("summary")!;
const options = Array.from(language.querySelectorAll("a"));
function syncLanguageLinks() {
  // The page title has a localized slug. Section IDs are shared across translations.
  const hash = document.querySelector("article h1:target") ? "" : location.hash;
  for (const link of options) {
    link.search = location.search;
    link.hash = hash;
  }
}
syncLanguageLinks();
languageTrigger.addEventListener("click", syncLanguageLinks);
window.addEventListener("hashchange", syncLanguageLinks);
function closeLanguageMenu(event: Event) {
  if (language.open && !event.composedPath().includes(language))
    language.open = false;
}
document.addEventListener("click", closeLanguageMenu);
document.addEventListener("focusin", closeLanguageMenu);
language.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && language.open) {
    language.open = false;
    languageTrigger.focus();
  }
  if (event.key !== "ArrowDown" && event.key !== "ArrowUp") return;
  event.preventDefault();
  syncLanguageLinks();
  language.open = true;
  const index = options.findIndex((link) => link === document.activeElement);
  const step = event.key === "ArrowDown" ? 1 : -1;
  const start = index < 0 && step < 0 ? 0 : index;
  options[(start + step + options.length) % options.length].focus();
});
language.addEventListener("click", (event) => {
  if (event.target instanceof Element && event.target.closest("a")) {
    if (event.target.closest("[aria-current]")) {
      event.preventDefault();
      languageTrigger.focus();
    }
    language.open = false;
  }
});

const sidebar = document.querySelector<HTMLElement>(".sidebar");
const active = sidebar?.querySelector<HTMLElement>('[aria-current="page"]');
if (sidebar && active && active.offsetTop > sidebar.clientHeight * 0.75)
  sidebar.scrollTop = active.offsetTop - sidebar.clientHeight * 0.4;

const sections = Array.from(
  document.querySelectorAll<HTMLAnchorElement>(".page-outline a"),
).map((link) => ({
  link,
  target: document.getElementById(decodeURIComponent(link.hash.slice(1))),
}));
if (sections.length) {
  let current: HTMLAnchorElement | undefined;
  const onScroll = () => {
    const visible = sections.findLast(
      ({ target }) => target && target.getBoundingClientRect().top < 145,
    );
    const next = visible?.link ?? sections[0].link;
    if (next !== current) {
      current?.removeAttribute("aria-current");
      current = next;
      next.setAttribute("aria-current", "location");
    }
  };
  onScroll();
  window.addEventListener("scroll", onScroll, { passive: true });
}

enhanceCode(document);
