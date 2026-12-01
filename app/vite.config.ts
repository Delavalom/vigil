import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";

/** `VIGIL_MOCK=1 pnpm dev` runs the UI in a normal browser on recorded data (dev/mock.js). */
const mockBridge = (): Plugin => ({
  name: "vigil-mock-bridge",
  apply: "serve",
  transformIndexHtml: (html) =>
    process.env.VIGIL_MOCK ? html.replace("<head>", '<head><script src="/dev/mock.js"></script>') : html,
});

export default defineConfig({
  plugins: [react(), mockBridge()],
  clearScreen: false,
  server: { port: 1430, strictPort: true },
  build: {
    target: "safari18",
    rollupOptions: {
      input: { main: "index.html", inspector: "inspector.html", settings: "settings.html" },
    },
  },
});
