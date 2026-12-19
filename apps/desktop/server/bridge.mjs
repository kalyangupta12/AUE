// Local-only bridge connecting AUE Desktop UI to the real native Rust `aue.exe` engine.
// Security:
//   - Bound strictly to 127.0.0.1 (never exposed externally).
//   - Spawns the native binary with explicit argv arrays (zero shell interpolation).
//   - Streams real JSON telemetry from `aue --json`.

import http from "node:http";
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(__dirname, "..", "..", "..");
const port = Number(process.env.AUE_BRIDGE_PORT || 47821);

function resolveBinary() {
  const exe = process.platform === "win32" ? "aue.exe" : "aue";
  const candidates = [
    process.env.AUE_BINARY_PATH,
    path.join(repoRoot, "target", "release", exe),
    path.join(repoRoot, "target", "debug", exe),
  ].filter(Boolean);
  return candidates.find((p) => fs.existsSync(p)) || null;
}

const activeJobs = new Map(); // jobKey -> { child, latest, logs }

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let len = 0;
    req.on("data", (c) => {
      len += c.length;
      if (len > 1024 * 64) {
        reject(new Error("Request body too large"));
        req.destroy();
        return;
      }
      chunks.push(c);
    });
    req.on("end", () => {
      try {
        resolve(chunks.length ? JSON.parse(Buffer.concat(chunks).toString("utf8")) : {});
      } catch (e) {
        reject(e);
      }
    });
    req.on("error", reject);
  });
}

function sendJson(res, status, data) {
  res.writeHead(status, {
    "Content-Type": "application/json",
    "Cache-Control": "no-store",
  });
  res.end(JSON.stringify(data));
}

function runCliJson(binary, args) {
  return new Promise((resolve) => {
    const child = spawn(binary, [...args, "--json"], { windowsHide: true });
    let stdout = "";
    let stderr = "";
    child.stdout.on("data", (d) => { stdout += d.toString("utf8"); });
    child.stderr.on("data", (d) => { stderr += d.toString("utf8"); });
    child.on("close", (code) => {
      try {
        const parsed = JSON.parse(stdout.trim());
        resolve({ code, data: parsed, stderr: stderr.trim() });
      } catch {
        resolve({ code, data: null, raw: stdout.trim(), stderr: stderr.trim() });
      }
    });
    child.on("error", (err) => {
      resolve({ code: 1, data: { ok: false, error: err.message }, stderr: err.message });
    });
  });
}

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url || "/", `http://127.0.0.1:${port}`);
  const origin = req.headers.origin;
  if (origin && /^https?:\/\/(127\.0\.0\.1|localhost)(:\d+)?$/.test(origin)) {
    res.setHeader("Access-Control-Allow-Origin", origin);
    res.setHeader("Access-Control-Allow-Headers", "Content-Type");
    res.setHeader("Access-Control-Allow-Methods", "GET,POST,OPTIONS");
  }
  if (req.method === "OPTIONS") {
    res.writeHead(204);
    res.end();
    return;
  }

  const binary = resolveBinary();
  if (!binary) {
    sendJson(res, 503, { ok: false, error: "Native aue binary not built yet. Run `cargo build --release --bin aue`." });
    return;
  }

  try {
    if (req.method === "GET" && url.pathname === "/api/doctor") {
      const target = url.searchParams.get("path") || repoRoot;
      const result = await runCliJson(binary, ["doctor", "--path", target]);
      sendJson(res, result.code === 0 ? 200 : 500, { ...result.data, binaryPath: binary });
      return;
    }

    if (req.method === "GET" && url.pathname === "/api/jobs") {
      const result = await runCliJson(binary, ["list"]);
      const jobs = Array.isArray(result.data) ? result.data : [];
      const live = {};
      for (const [k, v] of activeJobs.entries()) {
        live[k] = v.latest;
      }
      sendJson(res, 200, { ok: true, jobs, live });
      return;
    }

    if (req.method === "POST" && url.pathname === "/api/inspect") {
      const body = await readBody(req);
      if (typeof body.url !== "string" || !body.url.trim()) {
        sendJson(res, 400, { ok: false, error: "Missing URL" });
        return;
      }
      const args = [];
      if (body.allowLocal) args.push("--allow-local");
      args.push("inspect", body.url.trim());
      if (typeof body.output === "string" && body.output.trim()) {
        args.push("--output", body.output.trim());
      }
      const result = await runCliJson(binary, args);
      sendJson(res, result.code === 0 ? 200 : 400, result.data || { ok: false, error: result.stderr || "Inspect failed" });
      return;
    }

    if (req.method === "POST" && url.pathname === "/api/extract") {
      const body = await readBody(req);
      if (typeof body.url !== "string" || !body.url.trim() || typeof body.output !== "string" || !body.output.trim()) {
        sendJson(res, 400, { ok: false, error: "Missing url or output path" });
        return;
      }
      const jobKey = typeof body.jobId === "string" && body.jobId.trim()
        ? body.jobId.trim()
        : `job-${Date.now()}`;
      const args = ["--json"];
      if (body.allowLocal) args.push("--allow-local");
      args.push("extract", body.url.trim(), "--output", body.output.trim(), "--job-id", jobKey);

      const child = spawn(binary, args, { windowsHide: true });
      const entry = { child, latest: { job_id: jobKey, state: "inspecting" }, stderr: "" };
      activeJobs.set(jobKey, entry);

      let buf = "";
      child.stdout.on("data", (d) => {
        buf += d.toString("utf8");
        const lines = buf.split(/\r?\n/);
        buf = lines.pop() || "";
        for (const line of lines) {
          if (!line.trim()) continue;
          try {
            entry.latest = JSON.parse(line);
          } catch {}
        }
      });
      child.stderr.on("data", (d) => { entry.stderr += d.toString("utf8"); });
      child.on("close", () => {
        activeJobs.delete(jobKey);
      });

      sendJson(res, 202, { ok: true, jobId: jobKey });
      return;
    }

    if (req.method === "POST" && url.pathname === "/api/replace-url") {
      const body = await readBody(req);
      if (!body.jobId || !body.url || !body.output) {
        sendJson(res, 400, { ok: false, error: "Missing jobId, url, or output" });
        return;
      }
      const args = [];
      if (body.allowLocal) args.push("--allow-local");
      args.push("replace-url", String(body.jobId), String(body.url), "--output", String(body.output));
      const result = await runCliJson(binary, args);
      sendJson(res, result.code === 0 ? 200 : 400, result.data || { ok: false, error: result.stderr || "Replace URL failed" });
      return;
    }

    if (req.method === "POST" && url.pathname === "/api/cancel") {
      const body = await readBody(req);
      const entry = activeJobs.get(body.jobId);
      if (entry && entry.child) {
        entry.child.kill("SIGINT");
        sendJson(res, 200, { ok: true });
        return;
      }
      sendJson(res, 404, { ok: false, error: "Active job not found" });
      return;
    }

    sendJson(res, 404, { ok: false, error: "Not found" });
  } catch (err) {
    sendJson(res, 500, { ok: false, error: err instanceof Error ? err.message : "Internal error" });
  }
});

server.listen(port, "127.0.0.1", () => {
  console.log(`AUE Desktop bridge listening on http://127.0.0.1:${port} (binary: ${resolveBinary() || "MISSING"})`);
});
