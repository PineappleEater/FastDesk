import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const app = here("../../apps/desktop");

export default defineConfig({
  plugins: [react()],
  // app.html runs the desktop app's own interface inside the home page.
  resolve: {
    alias: { "@app": `${app}/src` },
    dedupe: ["react", "react-dom", "lucide-react", "qrcode", "@tauri-apps/api"],
  },
  define: { __APP_VERSION__: JSON.stringify(JSON.parse(readFileSync(`${app}/package.json`, "utf8")).version) },
  server: { fs: { allow: [here("../..")] } },
  build: {
    outDir: "dist",
    sourcemap: false,
    rollupOptions: { input: { main: here("index.html"), app: here("app.html") } },
  },
});
