import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync } from "node:fs";

const motion = "virtual:lyric-motion";
const output = "src-tauri/target/lyric-motion.wasm";

export default {
  plugins: [
    {
      name: "lyric-motion",
      resolveId(id) {
        if (id === motion) return "\0" + motion;
      },
      load(id) {
        if (id !== "\0" + motion) return;
        for (const file of ["lib", "motion", "words"]) {
          this.addWatchFile(`lyric-motion/${file}.rs`);
        }
        mkdirSync("src-tauri/target", { recursive: true });
        execFileSync("rustc", [
          "lyric-motion/lib.rs",
          "--edition=2024",
          "--target=wasm32-unknown-unknown",
          "--crate-type=cdylib",
          "-Copt-level=s",
          "-Cstrip=symbols",
          "-o",
          output,
        ]);
        return `export default "${readFileSync(output, "base64")}";`;
      },
    },
  ],
  build: { copyPublicDir: false },
  server: {
    headers: {
      "Cross-Origin-Opener-Policy": "same-origin",
      "Cross-Origin-Embedder-Policy": "credentialless",
    },
  },
};
