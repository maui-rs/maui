import type { APIRoute } from "astro";
import { catalog } from "@plugins/plugins";

export function getStaticPaths() {
  return catalog.plugins.map((plugin) => ({
    params: { name: plugin.name },
    props: { plugin },
  }));
}

export const GET: APIRoute = ({ props }) => Response.json(props.plugin);
