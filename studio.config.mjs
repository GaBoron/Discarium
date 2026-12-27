import { resolve } from "node:path";
import wasm from "vite-plugin-wasm";
import i18next from "vite-plugin-i18next-loader";
const root = resolve("vendor/studio");
export default ({ mode }) => ({
  root,
  base: "./",
  build: {
    target: "esnext",
    outDir: resolve(mode === "package" ? "dist/studio" : "public/studio"),
    emptyOutDir: false,
  },
  esbuild: { jsx: "automatic" },
  resolve: { alias: { $: resolve(root, "src") } },
  worker: { format: "es", plugins: () => [wasm()] },
  plugins: [
    wasm(),
    i18next({
      paths: [resolve(root, "locales")],
      namespaceResolution: "basename",
    }),
    {
      name: "studio-version",
      resolveId(id) {
        if (id === "virtual:buildmeta") return id;
      },
      load(id) {
        if (id === "virtual:buildmeta")
          return (
            'export const BUILD_TIME="' +
            new Date().toISOString() +
            '", GIT_COMMIT="035e02026385dba29f1271f006775bb5e654389d";'
          );
      },
    },
  ],
});
