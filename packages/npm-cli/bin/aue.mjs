#!/usr/bin/env node
// Thin wrapper for AUE (Airborne Unpacking Engine) native CLI binary.
// Security:
//   - Resolves local/monorepo binary first, then version-pinned GitHub Release asset.
//   - Verifies exact pinned SHA-256 checksum before atomically writing the binary.
//   - Never executes arbitrary remote scripts or shell commands.

import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import https from "node:https";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const pkgRoot = path.resolve(__dirname, "..");

const VERSION = "0.1.0-alpha.0";
const PINNED_ASSETS = {
  "win32-x64": {
    filename: "aue.exe",
    url: `https://github.com/kalyangupta12/Airborne-Unpacking-Engine/releases/download/v${VERSION}/aue-v${VERSION}-win32-x64.exe`,
    sha256: "8e08d49a4ec5da2fd2bbe00ee928d143fb189ec95511f02f05bd198bb86fe200",
  },
};

function resolveExistingBinary() {
  const exe = process.platform === "win32" ? "aue.exe" : "aue";
  const platDir = path.join(pkgRoot, "native", `${process.platform}-${process.arch}`, exe);
  const monorepoRelease = path.resolve(pkgRoot, "..", "..", "target", "release", exe);
  const monorepoDebug = path.resolve(pkgRoot, "..", "..", "target", "debug", exe);
  const envOverride = process.env.AUE_BINARY_PATH ? path.resolve(process.env.AUE_BINARY_PATH) : null;
  const candidates = [envOverride, platDir, monorepoRelease, monorepoDebug].filter(Boolean);
  return candidates.find((p) => fs.existsSync(p)) || null;
}

function downloadWithRedirects(url, destPath, redirects = 0) {
  return new Promise((resolve, reject) => {
    if (redirects > 6) {
      reject(new Error("Too many redirects while downloading AUE binary"));
      return;
    }
    if (!url.startsWith("https://")) {
      reject(new Error(`Refusing non-HTTPS binary download URL: ${url}`));
      return;
    }
    const req = https.get(url, { headers: { "User-Agent": `aue-npm-cli/${VERSION}` } }, (res) => {
      if (res.statusCode && res.statusCode >= 300 && res.statusCode < 400 && res.headers.location) {
        res.resume();
        resolve(downloadWithRedirects(res.headers.location, destPath, redirects + 1));
        return;
      }
      if (res.statusCode !== 200) {
        res.resume();
        reject(new Error(`Download failed with HTTP ${res.statusCode} for ${url}`));
        return;
      }
      const hash = crypto.createHash("sha256");
      const out = fs.createWriteStream(destPath);
      res.on("data", (chunk) => hash.update(chunk));
      res.pipe(out);
      out.on("finish", () => {
        out.close(() => resolve(hash.digest("hex")));
      });
      out.on("error", reject);
      res.on("error", reject);
    });
    req.on("error", reject);
  });
}

async function ensureBinary() {
  const existing = resolveExistingBinary();
  if (existing) return existing;

  const key = `${process.platform}-${process.arch}`;
  const spec = PINNED_ASSETS[key];
  if (!spec) {
    throw new Error(
      [
        `No pre-built AUE v${VERSION} binary is published for ${key} yet.`,
        "Build from source with Rust:",
        "  git clone https://github.com/kalyangupta12/Airborne-Unpacking-Engine.git && cd Airborne-Unpacking-Engine && cargo build --release --bin aue",
        "Or set AUE_BINARY_PATH=/path/to/aue",
      ].join("\n")
    );
  }

  const destDir = path.join(pkgRoot, "native", key);
  const destPath = path.join(destDir, spec.filename);
  const tmpPath = `${destPath}.tmp-${process.pid}`;
  fs.mkdirSync(destDir, { recursive: true });

  console.error(`Fetching pinned AUE v${VERSION} binary for ${key}...`);
  try {
    const actualSha = await downloadWithRedirects(spec.url, tmpPath);
    if (actualSha.toLowerCase() !== spec.sha256.toLowerCase()) {
      fs.rmSync(tmpPath, { force: true });
      throw new Error(
        `SHA-256 verification failed! Expected ${spec.sha256}, got ${actualSha}. Refusing to run unverified binary.`
      );
    }
    fs.renameSync(tmpPath, destPath);
    if (process.platform !== "win32") {
      fs.chmodSync(destPath, 0o755);
    }
    return destPath;
  } catch (err) {
    fs.rmSync(tmpPath, { force: true });
    throw err;
  }
}

try {
  const binary = await ensureBinary();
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
} catch (err) {
  console.error(err instanceof Error ? err.message : String(err));
  process.exit(1);
}
