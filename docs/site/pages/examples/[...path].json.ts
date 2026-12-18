import type { APIRoute } from "astro";
import { codeToHtml } from "shiki";
import { examplePaths, exampleSource } from "@/lib/example-sources";

export const getStaticPaths = examplePaths;

export const GET: APIRoute = async ({ props }) => {
  const source = await exampleSource(props.file);
  const html = await codeToHtml(source, {
    lang: "rust",
    themes: { light: "github-light", dark: "github-dark" },
    defaultColor: false,
  });
  return Response.json({ html });
};
