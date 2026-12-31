import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";

// The development server adds an inline script for hot reload. The built page stays strict.
const devPolicy: Plugin = {
  name: "pahreba-dev-policy",
  apply: "serve",
  transformIndexHtml: (html) => html.replace("script-src 'self'", "script-src 'self' 'unsafe-inline'"),
};

export default defineConfig({
  plugins: [react(), tailwindcss(), devPolicy],
  build: { assetsInlineLimit: 0 },
  server: {
    host: "127.0.0.1",
    proxy: { "/pair": `http://127.0.0.1:${process.env.PAHREBA_GATEWAY_PORT ?? 4600}`, "/v1": { target: `ws://127.0.0.1:${process.env.PAHREBA_GATEWAY_PORT ?? 4600}`, ws: true } },
  },
});
