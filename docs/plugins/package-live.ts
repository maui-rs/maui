import { downloadTrend } from "./download-trend";
import { formatDate } from "./display";
import { loadUpdate } from "./live";
import { mountTabs } from "./package-tabs";
import type { Plugin } from "./plugins";

type Stats = Pick<
  Plugin,
  "name" | "version" | "downloads" | "downloadHistory" | "versions"
>;
const root = document.querySelector<HTMLElement>(".plugin-detail")!;
const zh = document.documentElement.lang === "zh";
const number = new Intl.NumberFormat(zh ? "zh-CN" : "en");
const trend = downloadTrend(zh);
mountTabs();

function versions(data: Stats) {
  const body = root.querySelector<HTMLTableSectionElement>(
    ".version-table tbody",
  )!;
  const template = body.rows[0];
  body.replaceChildren(
    ...data.versions.map((release) => {
      const row = template.cloneNode(true) as HTMLTableRowElement;
      const version = release.number;
      row.cells[0].textContent = version;
      if (release.yanked) {
        const badge = document.createElement("small");
        badge.textContent = zh ? "已撤回" : "Yanked";
        row.cells[0].append(badge);
      }
      row.cells[1].textContent = release.rust ?? "—";
      const date = row.querySelector("time")!;
      date.dateTime = release.date;
      date.textContent = formatDate(release.date, zh);
      row.cells[3].textContent =
        release.downloads == null ? "—" : number.format(release.downloads);
      const [docs, archive] = row.querySelectorAll("a");
      docs.href = `https://docs.rs/${data.name}/${version}/`;
      docs.setAttribute(
        "aria-label",
        version + (zh ? " API 文档" : " API docs"),
      );
      archive.href = `https://static.crates.io/crates/${data.name}/${data.name}-${version}.crate`;
      archive.setAttribute(
        "aria-label",
        (zh ? "下载 " : "Download ") + data.name + " " + version,
      );
      return row;
    }),
  );
}

async function refresh() {
  const { package: name, version } = root.dataset;
  const data = await loadUpdate<Stats | Plugin>(
    `packages/${name}.json?version=${version}`,
  );
  if (
    !data ||
    data.name !== name ||
    !data.versions?.length ||
    !data.downloadHistory?.daily?.length
  )
    return;
  if (data.version !== version) {
    if (!("readme" in data)) return;
    // Only load the Markdown renderer if a release arrived since the static build.
    const { updateRelease } = await import("./release");
    updateRelease(root, data, zh);
    mountTabs();
  }
  versions(data);
  const recent = trend(data.downloadHistory);
  const total = root.querySelector<HTMLElement>("[data-total]")!;
  total.hidden = data.downloads <= recent;
  total.querySelector("dd")!.textContent = number.format(data.downloads);
}

refresh().catch((error) =>
  console.warn("Could not refresh package data", error),
);
