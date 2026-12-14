#!/usr/bin/env node
import { spawnSync } from "node:child_process";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";

const platforms = {
  linux: { x64: "linux-x64", arm64: "linux-arm64" },
  darwin: { arm64: "macos-arm64" },
  win32: { x64: "windows-x64", arm64: "windows-arm64" },
};
const platform = platforms[process.platform]?.[process.arch];
if (!platform || (process.platform === "linux" && !process.report.getReport().header.glibcVersionRuntime)) {
  console.error("neu-jw: unsupported platform; Linux requires glibc. See https://github.com/xingwangzhe/neu-jw-cli/releases");
  process.exit(1);
}
const name = "@xingwangzhe/neu-jw-" + platform;
const require = createRequire(import.meta.url);
let root;
try {
  root = dirname(require.resolve(name + "/package.json"));
} catch {
  console.error("neu-jw: missing " + name + "; reinstall with optional dependencies enabled (--include=optional).");
  process.exit(1);
}
const result = spawnSync(join(root, "bundle", process.platform === "win32" ? "neu-jw.exe" : "neu-jw"), process.argv.slice(2), {stdio: "inherit"});
if (result.error) {
  console.error("neu-jw: " + result.error.message);
  process.exitCode = 1;
} else if (result.signal) {
  process.exitCode = 128 + ((await import("node:os")).constants.signals[result.signal] ?? 1);
} else {
  process.exitCode = result.status ?? 1;
}
