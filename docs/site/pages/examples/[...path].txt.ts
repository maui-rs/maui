import type { APIRoute } from "astro";
import { examplePaths, exampleSource } from "@/lib/example-sources";

export const getStaticPaths = examplePaths;

export const GET: APIRoute = async ({ props }) => {
  const source = await exampleSource(props.file);
  return new Response(source, {
    headers: { "Content-Type": "text/plain; charset=utf-8" },
  });
};
