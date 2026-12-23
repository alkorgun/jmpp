import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [svelte()],
  // The directory holds a .gitkeep, which lets the Go package compile before the first build.
  build: { emptyOutDir: false, assetsInlineLimit: 0 },
  server: {
    // Run jmpp-web next to `npm run dev`. It checks the origin, so keep the host.
    proxy: { "/api": "http://127.0.0.1:8080", "/files": "http://127.0.0.1:8080" },
  },
});
