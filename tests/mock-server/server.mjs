// Deterministic HTTP Range mock server for AUE integration & regression tests.
// Supports:
//   - Real byte ranges (206 Partial Content + Content-Range + ETag)
//   - ?mode=ignore-range   -> returns 200 OK ignoring Range header (Regression I)
//   - ?mode=truncate       -> cuts response body in half mid-stream (Regression B)
//   - ?mode=expired        -> returns 403 Forbidden (Regression H)
//   - ?mode=throttle       -> returns 429 once with Retry-After: 1, then 206
//   - ?mode=changed-etag   -> returns a different strong ETag
//   - /__stats             -> JSON request & byte counters

import http from "node:http";
import fs from "node:fs";
import path from "node:path";

const filePath = process.argv[2];
const port = Number(process.argv[3] || 18080);

if (!filePath || !fs.existsSync(filePath)) {
  console.error("Usage: node server.mjs <archive-file> [port]");
  process.exit(1);
}

const stat = fs.statSync(filePath);
const total = stat.size;
const stats = { requests: 0, rangeRequests: 0, bytesSent: 0, throttledOnce: false };

const server = http.createServer((req, res) => {
  const url = new URL(req.url || "/", `http://127.0.0.1:${port}`);

  if (url.pathname === "/__stats") {
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end(JSON.stringify({ ...stats, totalSize: total }));
    return;
  }

  stats.requests += 1;
  const mode = url.searchParams.get("mode") || "normal";
  const etag = mode === "changed-etag" ? '"aue-mock-v2"' : '"aue-mock-v1"';

  if (mode === "expired") {
    res.writeHead(403, { "Content-Type": "text/plain" });
    res.end("Signature expired");
    return;
  }

  if (mode === "throttle" && !stats.throttledOnce) {
    stats.throttledOnce = true;
    res.writeHead(429, { "Retry-After": "1", "Content-Type": "text/plain" });
    res.end("Rate limited");
    return;
  }

  const rangeHeader = req.headers.range;
  if (mode === "ignore-range" || !rangeHeader) {
    res.writeHead(200, {
      "Content-Type": "application/zip",
      "Content-Length": total,
      "Accept-Ranges": "bytes",
      ETag: etag,
    });
    const rs = fs.createReadStream(filePath);
    rs.on("data", (chunk) => {
      stats.bytesSent += chunk.length;
    });
    rs.pipe(res);
    return;
  }

  const match = /^bytes=(\d+)-(\d*)$/.exec(rangeHeader);
  if (!match) {
    res.writeHead(416, { "Content-Range": `bytes */${total}` });
    res.end();
    return;
  }

  stats.rangeRequests += 1;
  const start = Number(match[1]);
  const end = match[2] === "" ? total - 1 : Math.min(Number(match[2]), total - 1);
  if (start > end || start >= total) {
    res.writeHead(416, { "Content-Range": `bytes */${total}` });
    res.end();
    return;
  }

  const len = end - start + 1;
  res.writeHead(206, {
    "Content-Type": "application/octet-stream",
    "Content-Range": `bytes ${start}-${end}/${total}`,
    "Content-Length": len,
    "Accept-Ranges": "bytes",
    ETag: etag,
  });

  if (mode === "truncate" && len > 64) {
    const half = Math.floor(len / 2);
    const rs = fs.createReadStream(filePath, { start, end: start + half - 1 });
    rs.on("data", (chunk) => {
      stats.bytesSent += chunk.length;
    });
    rs.on("end", () => res.destroy());
    rs.pipe(res);
    return;
  }

  const rs = fs.createReadStream(filePath, { start, end });
  rs.on("data", (chunk) => {
    stats.bytesSent += chunk.length;
  });
  rs.pipe(res);
});

server.listen(port, "127.0.0.1", () => {
  console.log(`AUE mock server listening on http://127.0.0.1:${port}/archive.zip (${total} bytes, file=${path.basename(filePath)})`);
});
