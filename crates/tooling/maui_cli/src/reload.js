// Loaded only by interactive Web previews. Keep the last successful page on errors.
(() => {
    const script = new URL(document.currentScript.src);
    const revision = script.searchParams.get("v");
    const endpoint = new URL("__maui_revision", script);
    async function check() {
        try {
            const res = await fetch(endpoint, { cache: "no-store" });
            if (res.ok && await res.text() !== revision) {
                location.reload();
                return;
            }
        } catch {
            // The server may be restarting.
        }
        setTimeout(check, document.hidden ? 2000 : 500);
    }
    setTimeout(check, 500);
})();
