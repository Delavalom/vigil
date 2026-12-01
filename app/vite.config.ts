import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1430, strictPort: true },
  build: {
    target: "safari18",
    rollupOptions: {
      input: { main: "index.html", inspector: "inspector.html", settings: "settings.html" },
    },
  },
});
