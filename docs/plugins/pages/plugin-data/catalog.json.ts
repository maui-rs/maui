import { catalog } from "@plugins/plugins";

// The listing stays small even when individual packages have long READMEs.
export function GET() {
  return Response.json({
    updated: catalog.updated,
    plugins: catalog.plugins.map(
      ({ readme, versions, content, ...summary }) => summary,
    ),
  });
}
