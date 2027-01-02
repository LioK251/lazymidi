import { configDefaults, defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
export default defineConfig({
  plugins: [react()],
  server: { port: 1420, strictPort: true },
  clearScreen: false,
  test: { environment: "jsdom", exclude: [...configDefaults.exclude, "artifacts/**"] },
});
