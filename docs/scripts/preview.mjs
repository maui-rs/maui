import { createServer } from "node:http";
import { parseArgs } from "node:util";
import sirv from "sirv";
import { pluginApi, redirectPage } from "./local-plugins.mjs";

const { values } = parseArgs({
  options: {
    port: { type: "string", default: "4321" },
    host: { type: "string", default: "localhost" },
  },
});
const docs = sirv("dist", { dev: true });
const plugins = sirv("dist-plugins", { dev: true });

createServer((req, res) => {
  if (redirectPage(req, res) || pluginApi(req, res)) return;
  const pathname = new URL(req.url, "http://localhost").pathname;
  const handle =
    /^\/(?:plugins|zh\/plugins|plugin-(?:assets|data|search))(?:\/|$)/.test(
      pathname,
    )
      ? plugins
      : docs;
  handle(req, res);
}).listen(Number(values.port), values.host, () => {
  console.log(`MAUI preview at http://${values.host}:${values.port}/`);
});
