export function enhanceCode(root: ParentNode) {
  const zh = document.documentElement.lang === "zh";
  const copy = zh ? "复制代码" : "Copy code";
  const done = zh ? "已复制" : "Copied";
  for (const pre of root.querySelectorAll<HTMLPreElement>(
    ".article-body pre",
  )) {
    const frame = document.createElement("div");
    frame.className = "code-frame";
    const toolbar = document.createElement("div");
    toolbar.className = "code-header";
    const label =
      pre.dataset.language || pre.querySelector("code")?.dataset.language || "";
    toolbar.textContent = label === "sh" ? (zh ? "终端" : "Terminal") : label;
    const button = document.createElement("button");
    button.className = "copy";
    button.textContent = copy;
    toolbar.append(button);
    pre.before(frame);
    frame.append(toolbar, pre);
  }

  for (const button of root.querySelectorAll<HTMLButtonElement>(
    "button.copy",
  )) {
    const initial = button.textContent;
    let reset: ReturnType<typeof setTimeout>;
    button.addEventListener("click", async () => {
      const scope = button.closest(".code-frame");
      const content = scope?.querySelector<HTMLElement>("pre:not([hidden])");
      if (!content) return;
      try {
        await navigator.clipboard.writeText(
          content.dataset.commands ?? content.innerText.trimEnd(),
        );
        button.textContent = done;
      } catch {
        window.getSelection()?.selectAllChildren(content);
        button.textContent = zh ? "已选中" : "Selected";
      }
      clearTimeout(reset);
      reset = setTimeout(() => {
        button.textContent = initial;
      }, 1600);
    });
  }
}
