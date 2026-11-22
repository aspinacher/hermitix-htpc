import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";

export default defineConfig({
  plugins: [react()],
  base: "/docs-editor/",
  build: {
    outDir: "dist",
    assetsDir: "assets"
  }
});
