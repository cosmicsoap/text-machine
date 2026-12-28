import { defineConfig } from "vite";

// Configuration recommandée par Tauri : port fixe, console conservée pour les
// messages de Rust.
export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
  },
});
