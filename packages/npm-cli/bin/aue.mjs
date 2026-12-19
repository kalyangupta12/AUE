#!/usr/bin/env node
// Thin wrapper for AUE (Airborne Unpacking Engine) native CLI binary.
// Security: resolves a local/pinned platform binary only. Never executes arbitrary remote scripts.

import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(__dirname, "..");

function resolveCandidatePaths() {
  const exe = process.platform === "win32" ? "aue.exe" : "aue";
  const platDir = path.join(pkgRoot, "native", `${process.platform}-${process.arch}`, exe);
  const monorepoRelease = path.resolve(pkgRoot, "..", "..", "target", "release", exe);
  const monorepoDebug = path.resolve(pkgRoot, "..", "..", "target", "debug", exe);
  const envOverride = process.env.AUE_BINARY_PATH ? path.resolve(process.env.AUE_BINARY_PATH) : null;
  return [envOverride, platDir, monorepoRelease, monorepoDebug].filter(Boolean);
}

const candidates = resolveCandidatePaths();
const binary = candidates.find((p) => fs.existsSync(p));

if (!binary) {
  console.error(
    [
      `AUE native binary not found for ${process.platform}-${process.arch}.`,
      "Checked paths:",
      ...candidates.map((c) => `  - ${c}`),
      "",
      "To build from source:",
      "  cargo build --release --bin aue",
      "Or set AUE_BINARY_PATH=/path/to/aue",
      "Or download a verified release binary from https://github.com/kalyangupta12/AUE/releases",
    ].join("\n")
  );
  process.exit(1);
}

const child = spawn(binary, process.argv.slice(2), { stdio: "inherit" });
child.on("error", (err) => {
  console.error(`Failed to launch AUE binary (${binary}): ${err.message}`);
  process.exit(1);
});
child.on("exit", (code, signal) => {
  if (signal) {
    process.kill(process.pid, signal);
    return;
  }
  process.exit(code ?? 1);
});
