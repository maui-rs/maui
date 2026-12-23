let unmount = () => {};
export function mountTabs() {
  unmount();
  const controller = new AbortController();
  const { signal } = controller;
  const rail = document.querySelector<HTMLElement>(".package-tabs")!;
  const tabs = Array.from(rail.querySelectorAll("a"), (link) => {
    const key = link.id.slice("tab-".length);
    if (!link.hash) link.search = location.search;
    const panel =
      document.getElementById("panel-" + key) ?? document.getElementById(key)!;
    // Without JS the links jump to sections. Once tabs take over, the URL
    // selects a tab without making the browser focus or scroll to its panel.
    panel.id = `panel-${key}`;
    link.setAttribute("role", "tab");
    link.setAttribute("aria-controls", panel.id);
    panel.setAttribute("role", "tabpanel");
    panel.tabIndex = 0;
    return { link, panel };
  });
  rail.setAttribute("role", "tablist");

  let current = -1;
  function alignIndicator() {
    const { link } = tabs[current];
    rail.style.setProperty("--tab-x", link.offsetLeft + "px");
    rail.style.setProperty("--tab-width", link.offsetWidth + "px");
  }

  function select(index: number) {
    if (index === current) return;
    rail.classList.toggle("switching", current !== -1);
    const next = tabs[index].panel;
    next.classList.toggle("entering", current !== -1);
    next.style.setProperty("--slide-from", index > current ? "8px" : "-8px");
    current = index;
    tabs.forEach(({ link, panel }, i) => {
      const active = i === index;
      link.setAttribute("aria-selected", String(active));
      link.tabIndex = active ? 0 : -1;
      panel.hidden = !active;
    });
    alignIndicator();
    const { link } = tabs[index];
    // Reveal a clipped tab on narrow screens without scrolling the document.
    const viewport = rail.parentElement!;
    const left = link.offsetLeft - viewport.scrollLeft;
    if (left < 0 || left + link.offsetWidth > viewport.clientWidth) {
      viewport.scrollLeft =
        link.offsetLeft + (link.offsetWidth - viewport.clientWidth) / 2;
    }
  }

  function restore() {
    if (location.hash === "#readme")
      history.replaceState(
        history.state,
        "",
        location.pathname + location.search,
      );
    select(
      Math.max(
        0,
        tabs.findIndex(({ link }) => link.hash === location.hash),
      ),
    );
  }

  function activate(index: number) {
    if (current === index) return;
    const { link } = tabs[index];
    history.pushState(
      null,
      "",
      location.pathname + location.search + link.hash,
    );
    select(index);
    link.focus({ preventScroll: true });
    if (
      tabs[index].panel.getBoundingClientRect().top <
      rail.getBoundingClientRect().bottom
    )
      tabs[index].panel.scrollIntoView({ block: "start" });
  }

  tabs.forEach(({ link }, index) => {
    link.addEventListener(
      "click",
      (event) => {
        if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
          return;
        event.preventDefault();
        activate(index);
      },
      { signal },
    );
    link.addEventListener(
      "keydown",
      (event) => {
        const target = {
          ArrowLeft: (index + tabs.length - 1) % tabs.length,
          ArrowRight: (index + 1) % tabs.length,
          Home: 0,
          End: tabs.length - 1,
          " ": index,
        }[event.key];
        if (target === undefined) return;
        event.preventDefault();
        activate(target);
      },
      { signal },
    );
  });

  restore();
  window.addEventListener("popstate", restore, { signal });
  window.addEventListener("hashchange", restore, { signal });
  const resize = new ResizeObserver(alignIndicator);
  for (const { link } of tabs) resize.observe(link);

  unmount = () => {
    resize.disconnect();
    controller.abort();
  };
}
