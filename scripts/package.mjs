import { existsSync, readFileSync, renameSync, rmSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join } from "node:path";

const cargoToml = readFileSync("src-tauri/Cargo.toml", "utf8");
const match = cargoToml.match(/^version\s*=\s*"([^"]+)"/m);
if (!match) {
  throw new Error("Could not read version from src-tauri/Cargo.toml");
}
const version = match[1];

const result = spawnSync("tauri", ["build", ...process.argv.slice(2)], {
  stdio: "inherit",
  shell: true,
});
if (result.error) {
  throw result.error;
}
if (result.status !== 0) {
  process.exit(result.status ?? 1);
}

const nsisDir = join("src-tauri", "target", "release", "bundle", "nsis");
const source = join(nsisDir, `Discarium_${version}_x64-setup.exe`);
const target = join(nsisDir, `Discarium-${version}.exe`);
if (existsSync(source)) {
  rmSync(target, { force: true });
  renameSync(source, target);
}
