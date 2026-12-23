import { formatDate, trendModel } from "./display";
import type { Plugin } from "./plugins";

export function downloadTrend(zh: boolean) {
  const chart = document.querySelector<HTMLElement>(".download-trend")!;
  const input = chart.querySelector<HTMLInputElement>('input[type="range"]')!;
  const marker = chart.querySelector<HTMLElement>(".trend-marker")!;
  const count = chart.querySelector("strong")!;
  const label = chart.querySelector("figcaption span")!;
  let data = trendModel(JSON.parse(chart.dataset.history!), zh);
  let active = -1;

  function show(i: number) {
    if (i === active) return;
    active = i;
    const { date, value, x, y } = data.points[i];
    input.value = String(i);
    count.textContent = data.number.format(value);
    label.textContent = formatDate(date, zh);
    input.setAttribute(
      "aria-valuetext",
      label.textContent + ", " + count.textContent,
    );
    marker.style.left = x / 3 + "%";
    marker.style.top = y * 1.25 + "%";
  }
  function reset() {
    show(data.last);
    count.textContent = data.number.format(data.total);
    label.textContent = data.period;
    active = -1;
  }
  input.hidden = !data.last;
  reset();
  input.addEventListener("focus", () => show(input.valueAsNumber));
  input.addEventListener("input", () => show(input.valueAsNumber));
  input.addEventListener("pointermove", (event) => {
    if (event.pointerType !== "mouse") return;
    const rect = input.getBoundingClientRect();
    const fraction = (event.clientX - rect.left) / rect.width;
    show(Math.round(data.last * Math.max(0, Math.min(1, fraction))));
  });
  input.addEventListener("pointerleave", (event) => {
    if (event.pointerType === "mouse" && !input.matches(":focus-visible"))
      reset();
  });
  document.addEventListener("pointerdown", (event) => {
    if (active !== -1 && event.target !== input) reset();
  });
  input.addEventListener("blur", reset);

  return (history: Plugin["downloadHistory"]) => {
    if (JSON.stringify(history) === chart.dataset.history) return data.total;
    data = trendModel(history, zh);
    const { points, last, line, area, number, firstLabel, lastLabel } = data;
    chart.querySelector(".trend-plot")!.classList.toggle("single", !last);
    chart.querySelector("polygon")!.setAttribute("points", area);
    chart.querySelector("polyline")!.setAttribute("points", line);
    const axis = chart.querySelector<HTMLElement>(".trend-axis")!;
    axis.hidden = !last;
    axis.firstElementChild!.textContent = firstLabel;
    axis.lastElementChild!.textContent = lastLabel;
    input.hidden = !last;
    input.max = String(last);
    const body = chart.querySelector("tbody")!;
    const template = body.rows[0];
    body.replaceChildren(
      ...points.toReversed().map(({ date, value }) => {
        const row = template.cloneNode(true) as HTMLTableRowElement;
        const time = row.querySelector("time")!;
        time.dateTime = date;
        time.textContent = formatDate(date, zh);
        row.cells[1].textContent = number.format(value);
        return row;
      }),
    );
    chart.dataset.history = JSON.stringify(history);
    active = -1;
    reset();
    return data.total;
  };
}
