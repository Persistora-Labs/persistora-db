/// <reference types="vitest/config" />
import { fileURLToPath } from "node:url";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// Studio talks to the API on its own origin: in development and `vite preview` the
// paths below are proxied to PERSISTORA_STUDIO_API; in the container nginx does the same.
// Credentials never appear in this configuration or in the bundle.
const api = process.env.PERSISTORA_STUDIO_API ?? "http://127.0.0.1:8080";
const proxy = Object.fromEntries(["/v1", "/health", "/ready"].map((p) => [p, { target: api, changeOrigin: false }]));

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: {
    alias: {
      // Studio uses the TypeScript SDK from source: one client implementation.
      "@persistora-labs/sdk": fileURLToPath(new URL("../sdk/typescript/src/index.ts", import.meta.url)),
    },
  },
  server: { port: 5173, strictPort: true, proxy },
  preview: { port: 4173, strictPort: true, proxy },
  build: { sourcemap: false, target: "es2022", chunkSizeWarningLimit: 400 },
  test: { environment: "jsdom", include: ["src/**/*.test.{ts,tsx}"] },
});
