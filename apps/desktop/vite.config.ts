import { defineConfig } from "vitest/config";
import solid from "vite-plugin-solid";
import { languages } from "./scripts/languages.mjs";

export default defineConfig({
  plugins: [solid(), languages()],
  base: "./",
  clearScreen: false,
  test: { environment: "node", include: ["src/**/*.test.ts"] },
  server: { port: 5183, strictPort: true },
  build: {
    target: "es2022",
    modulePreload: { polyfill: false },
    reportCompressedSize: false,
    chunkSizeWarningLimit: 700,
  },
});
