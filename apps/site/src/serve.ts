// Serves dist/ on this computer with the headers of _headers, for the tests and for a look.
import { resolve } from "node:path";
import { headers } from "./build.ts";

const dist = resolve(import.meta.dirname, "../dist");
const sent = Object.fromEntries(headers.split("\n").slice(1).filter(Boolean).map((line) => line.trim().split(/: (.*)/).slice(0, 2)));

Bun.serve({
  hostname: "127.0.0.1",
  port: Number(process.env.PORT ?? 4621),
  async fetch(request) {
    let path = new URL(request.url).pathname;
    if (path.endsWith("/")) path += "index.html";
    const file = Bun.file(resolve(dist, `.${path}`));
    if (!resolve(dist, `.${path}`).startsWith(`${dist}/`) || !(await file.exists())) return new Response("not found", { status: 404 });
    return new Response(file, { headers: sent });
  },
});
