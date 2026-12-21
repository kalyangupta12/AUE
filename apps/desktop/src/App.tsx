import { useEffect, useState, useCallback } from "react";
import {
  Box,
  Download,
  History,
  HelpCircle,
  List,
  Plus,
  RefreshCw,
  Settings,
  Sun,
  Moon,
  Link2,
  X,
} from "lucide-react";

type View = "downloads" | "queue" | "history" | "settings" | "help";

interface JobRecord {
  id: string;
  label: string;
  redacted_source: string;
  destination_dir: string;
  state: string;
  completed_entries: number;
  selected_entries: number;
  compressed_total_bytes: number | null;
  uncompressed_total_bytes: number | null;
  verified_bytes: number;
  reused_bytes: number;
  net_payload_lifetime_bytes: number;
  error_code: string | null;
  error_message: string | null;
  updated_at_ms: number;
}

interface DoctorInfo {
  ok: boolean;
  version: string;
  codecs: string[];
  db_path: string;
  free_bytes: number;
  free_gib: number;
  free_gb: number;
  binaryPath?: string;
  mode?: string;
}

interface InspectPayload {
  ok: boolean;
  format?: string;
  compressed_bytes?: number;
  uncompressed_bytes?: number;
  entries?: number;
  metadata_bytes_transferred?: number;
  has_encryption?: boolean;
  has_unsupported_method?: boolean;
  has_symlinks?: boolean;
  error?: string;
  storage_plan?: {
    fits: boolean;
    peak_required_bytes: number;
    available_bytes: number;
    estimated_temp_avoided_bytes: number;
  };
}

interface TauriInternals {
  invoke: <T>(cmd: string, args?: Record<string, unknown>) => Promise<T>;
}

function getTauri(): TauriInternals | null {
  const w = window as unknown as { __TAURI_INTERNALS__?: TauriInternals };
  return w.__TAURI_INTERNALS__ ?? null;
}

function fmtBytes(n: number | null | undefined): string {
  if (n === null || n === undefined) return "0 B";
  const gib = 1024 ** 3;
  const mib = 1024 ** 2;
  if (n >= gib) return `${(n / gib).toFixed(2)} GiB`;
  if (n >= mib) return `${(n / mib).toFixed(2)} MiB`;
  if (n >= 1024) return `${(n / 1024).toFixed(1)} KiB`;
  return `${n} B`;
}

function stateChipClass(state: string): string {
  if (state === "completed") return "chip chip--ok";
  if (state === "failed" || state === "storage_blocked") return "chip chip--bad";
  if (state === "waiting_for_fresh_url" || state === "paused") return "chip chip--amber";
  return "chip chip--cool";
}

export default function App() {
  const isTauri = Boolean(getTauri());
  const [view, setView] = useState<View>("downloads");
  const [mode, setMode] = useState<"dark" | "light">(
    () => (document.documentElement.dataset.mode === "light" ? "light" : "dark")
  );
  const [doctor, setDoctor] = useState<DoctorInfo | null>(null);
  const [bridgeError, setBridgeError] = useState<string | null>(null);
  const [jobs, setJobs] = useState<JobRecord[]>([]);
  const [live, setLive] = useState<Record<string, Record<string, unknown>>>({});
  const [showNew, setShowNew] = useState(false);

  const [newUrl, setNewUrl] = useState("");
  const [newOutput, setNewOutput] = useState("C:\\AUE-Downloads");
  const [allowLocal, setAllowLocal] = useState(false);
  const [inspectRes, setInspectRes] = useState<InspectPayload | null>(null);
  const [inspecting, setInspecting] = useState(false);
  const [starting, setStarting] = useState(false);

  const [replaceTarget, setReplaceTarget] = useState<JobRecord | null>(null);
  const [replaceUrlVal, setReplaceUrlVal] = useState("");
  const [replaceMsg, setReplaceMsg] = useState<string | null>(null);

  const toggleTheme = () => {
    const next = mode === "dark" ? "light" : "dark";
    setMode(next);
    document.documentElement.dataset.mode = next;
    localStorage.setItem("aue-mode", next);
  };

  const refresh = useCallback(async () => {
    const tauri = getTauri();
    if (tauri) {
      try {
        const [d, j] = await Promise.all([
          tauri.invoke<DoctorInfo>("aue_doctor", { path: newOutput || null }),
          tauri.invoke<JobRecord[]>("aue_list_jobs"),
        ]);
        setDoctor(d);
        setJobs(Array.isArray(j) ? j : []);
        setBridgeError(null);
      } catch (err) {
        setBridgeError(String(err));
      }
      return;
    }

    try {
      const [dRes, jRes] = await Promise.all([
        fetch("/api/doctor"),
        fetch("/api/jobs"),
      ]);
      if (!dRes.ok || !jRes.ok) {
        setBridgeError("Local AUE engine bridge is offline. Launch AUE Desktop EXE or run `node apps/desktop/server/bridge.mjs`.");
        return;
      }
      const d = await dRes.json();
      const j = await jRes.json();
      setDoctor(d);
      setJobs(Array.isArray(j.jobs) ? j.jobs : []);
      setLive(j.live || {});
      setBridgeError(null);
    } catch {
      setBridgeError("Local AUE engine bridge is offline. Launch AUE Desktop EXE or run `node apps/desktop/server/bridge.mjs`.");
    }
  }, [newOutput]);

  useEffect(() => {
    refresh();
    const timer = setInterval(refresh, 1500);
    return () => clearInterval(timer);
  }, [refresh]);

  const handleAnalyze = async () => {
    setInspecting(true);
    setInspectRes(null);
    const tauri = getTauri();
    try {
      if (tauri) {
        const data = await tauri.invoke<InspectPayload>("aue_inspect", {
          url: newUrl.trim(),
          output: newOutput.trim() || null,
          allowLocal,
        });
        setInspectRes(data);
      } else {
        const res = await fetch("/api/inspect", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ url: newUrl, output: newOutput, allowLocal }),
        });
        setInspectRes(await res.json());
      }
    } catch (err) {
      setInspectRes({ ok: false, error: err instanceof Error ? err.message : String(err) });
    } finally {
      setInspecting(false);
    }
  };

  const handleStart = async () => {
    setStarting(true);
    const tauri = getTauri();
    try {
      if (tauri) {
        await tauri.invoke<string>("aue_start_extract", {
          url: newUrl.trim(),
          output: newOutput.trim(),
          allowLocal,
          jobId: null,
        });
        setShowNew(false);
        setInspectRes(null);
        setNewUrl("");
        refresh();
      } else {
        const res = await fetch("/api/extract", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ url: newUrl, output: newOutput, allowLocal }),
        });
        if (res.ok) {
          setShowNew(false);
          setInspectRes(null);
          setNewUrl("");
          refresh();
        }
      }
    } catch (err) {
      setInspectRes({ ok: false, error: err instanceof Error ? err.message : String(err) });
    } finally {
      setStarting(false);
    }
  };

  const handleReplaceUrl = async () => {
    if (!replaceTarget) return;
    setReplaceMsg("Validating replacement URL manifest fingerprint...");
    const tauri = getTauri();
    try {
      if (tauri) {
        await tauri.invoke<string>("aue_start_extract", {
          jobId: replaceTarget.id,
          url: replaceUrlVal.trim(),
          output: replaceTarget.destination_dir,
          allowLocal,
        });
        setReplaceTarget(null);
        setReplaceUrlVal("");
        setReplaceMsg(null);
        refresh();
      } else {
        const res = await fetch("/api/replace-url", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({
            jobId: replaceTarget.id,
            url: replaceUrlVal,
            output: replaceTarget.destination_dir,
            allowLocal,
          }),
        });
        const data = await res.json();
        if (res.ok) {
          setReplaceTarget(null);
          setReplaceUrlVal("");
          setReplaceMsg(null);
          refresh();
        } else {
          setReplaceMsg(data.error || "Replacement URL failed validation.");
        }
      }
    } catch (err) {
      setReplaceMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const activeJobs = jobs.filter((j) => !["completed", "canceled", "failed"].includes(j.state));
  const historyJobs = jobs.filter((j) => ["completed", "canceled", "failed"].includes(j.state));
  const visibleJobs = view === "history" ? historyJobs : view === "queue" ? activeJobs : jobs;

  return (
    <div className="shell">
      <aside className="sidebar" aria-label="Primary navigation">
        <div className="sb-brand">
          <Box size={18} />
          <span>AUE Desktop</span>
        </div>
        <button className={`sb-btn ${view === "downloads" ? "sb-btn--active" : ""}`} onClick={() => setView("downloads")}>
          <Download size={16} /> Downloads
        </button>
        <button className={`sb-btn ${view === "queue" ? "sb-btn--active" : ""}`} onClick={() => setView("queue")}>
          <List size={16} /> Queue ({activeJobs.length})
        </button>
        <button className={`sb-btn ${view === "history" ? "sb-btn--active" : ""}`} onClick={() => setView("history")}>
          <History size={16} /> History ({historyJobs.length})
        </button>
        <button className={`sb-btn ${view === "settings" ? "sb-btn--active" : ""}`} onClick={() => setView("settings")}>
          <Settings size={16} /> Settings
        </button>
        <button className={`sb-btn ${view === "help" ? "sb-btn--active" : ""}`} onClick={() => setView("help")}>
          <HelpCircle size={16} /> Help
        </button>

        <div className="sb-footer">
          <span className="measured">{doctor ? `v${doctor.version}` : "Offline"}</span>
          <span>{doctor ? `${doctor.free_gib.toFixed(1)} GiB free` : "Connecting..."}</span>
        </div>
      </aside>

      <div className="main">
        <header className="topbar">
          <h1>
            {view === "downloads" && "Downloads"}
            {view === "queue" && "Active Queue"}
            {view === "history" && "History"}
            {view === "settings" && "Settings"}
            {view === "help" && "Help & Diagnostics"}
          </h1>
          <div className="topbar__actions">
            <button className="btn btn--ghost" onClick={refresh} title="Refresh state">
              <RefreshCw size={15} /> Refresh
            </button>
            <button className="btn btn--ghost" onClick={toggleTheme} aria-label="Toggle theme">
              {mode === "dark" ? <Sun size={15} /> : <Moon size={15} />}
            </button>
            <button className="btn btn--primary" onClick={() => setShowNew(true)} disabled={Boolean(bridgeError)}>
              <Plus size={16} /> New Download
            </button>
          </div>
        </header>

        <main className="content">
          {bridgeError && (
            <div className="alert" role="alert">
              {bridgeError}
            </div>
          )}

          {(view === "downloads" || view === "queue" || view === "history") && (
            <>
              <div className="stats-row">
                <div>
                  <div className="lbl">Engine</div>
                  <div className="val">{doctor ? (isTauri ? "Native (Tauri v2)" : "Connected (local)") : "Disconnected"}</div>
                </div>
                <div>
                  <div className="lbl">Free Space</div>
                  <div className="val">{doctor ? `${doctor.free_gib.toFixed(2)} GiB (${doctor.free_gb.toFixed(1)} GB)` : "Unavailable"}</div>
                </div>
                <div>
                  <div className="lbl">Jobs Recorded</div>
                  <div className="val">{jobs.length}</div>
                </div>
              </div>

              {visibleJobs.length === 0 ? (
                <div className="panel empty-state">
                  <h2>No archives here yet</h2>
                  <p>Paste a direct HTTP/HTTPS ZIP or ZIP64 link to inspect its manifest and extract directly without saving the full archive.</p>
                  <button className="btn btn--primary" onClick={() => setShowNew(true)} disabled={Boolean(bridgeError)}>
                    <Plus size={16} /> New Download
                  </button>
                </div>
              ) : (
                visibleJobs.map((j) => {
                  const total = j.uncompressed_total_bytes || 0;
                  const committed = j.verified_bytes + j.reused_bytes;
                  const pct = total > 0 ? Math.min(100, (committed / total) * 100) : j.state === "completed" ? 100 : 0;
                  const liveSnap = live[j.id];
                  return (
                    <article className="job-card" key={j.id}>
                      <div className="job-card__head">
                        <div>
                          <strong>{j.label}</strong>{" "}
                          <span className={stateChipClass(j.state)}>{j.state}</span>
                        </div>
                        <div style={{ display: "flex", gap: "0.4rem" }}>
                          {j.state === "waiting_for_fresh_url" && (
                            <button className="btn btn--primary" onClick={() => { setReplaceTarget(j); setReplaceUrlVal(""); setReplaceMsg(null); }}>
                              <Link2 size={14} /> Replace URL
                            </button>
                          )}
                        </div>
                      </div>
                      <div className="bar-track" aria-label="Committed verification progress">
                        <div className="bar-seg--ok" style={{ width: `${pct.toFixed(1)}%` }} />
                        {liveSnap && j.state !== "completed" && (
                          <div className="bar-seg--cool" style={{ width: "8%" }} />
                        )}
                      </div>
                      <div className="job-card__meta">
                        <span className="measured">{j.completed_entries}/{j.selected_entries} files</span>
                        <span className="measured">{fmtBytes(j.verified_bytes)} verified</span>
                        <span className="measured">{fmtBytes(j.reused_bytes)} reused</span>
                        <span className="measured">{fmtBytes(j.net_payload_lifetime_bytes)} net</span>
                        <span>{j.redacted_source}</span>
                      </div>
                      {j.error_message && (
                        <div className="alert alert--amber">
                          {j.error_message}
                        </div>
                      )}
                    </article>
                  );
                })
              )}
            </>
          )}

          {view === "settings" && (
            <div className="panel" style={{ display: "grid", gap: "0.9rem" }}>
              <div className="field">
                <label>Default output directory</label>
                <input type="text" value={newOutput} onChange={(e) => setNewOutput(e.target.value)} />
              </div>
              <label style={{ display: "flex", gap: "0.5rem", alignItems: "center", cursor: "pointer" }}>
                <input type="checkbox" checked={allowLocal} onChange={(e) => setAllowLocal(e.target.checked)} />
                <span>Allow localhost/private-network URLs (testing only)</span>
              </label>
              <div className="measured" style={{ color: "var(--color-muted)" }}>
                SQLite DB: {doctor?.db_path || "Not connected"}
              </div>
              <div className="measured" style={{ color: "var(--color-muted)" }}>
                Runtime Mode: {isTauri ? "Native Windows Tauri v2 (in-process Rust engine)" : (doctor?.binaryPath || "Not connected")}
              </div>
            </div>
          )}

          {view === "help" && (
            <div className="panel" style={{ display: "grid", gap: "0.65rem" }}>
              <h2 style={{ margin: 0, fontSize: "1.05rem" }}>About AUE Desktop</h2>
              <p style={{ margin: 0, color: "var(--color-muted)" }}>
                {isTauri
                  ? "Running the native AUE Rust engine directly inside this desktop window (no console, no external server). Archive links stay strictly on your machine."
                  : "Connected to the local loopback bridge (`127.0.0.1:47821`), which spawns the compiled native `aue.exe` binary and streams real JSON telemetry from SQLite."}
              </p>
              <p className="measured" style={{ margin: 0, color: "var(--color-ink-2)" }}>
                Codecs verified: Stored (0), Deflate (8), Zstandard (93)
              </p>
            </div>
          )}
        </main>
      </div>

      {showNew && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="New Download">
          <div className="modal">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <h2>New Remote Archive</h2>
              <button className="btn btn--ghost" onClick={() => setShowNew(false)} aria-label="Close">
                <X size={16} />
              </button>
            </div>
            <div className="field">
              <label htmlFor="dl-url">Direct HTTP/HTTPS ZIP URL</label>
              <input id="dl-url" type="url" placeholder="https://example.com/archive.zip" value={newUrl} onChange={(e) => setNewUrl(e.target.value)} />
            </div>
            <div className="field">
              <label htmlFor="dl-out">Local destination directory</label>
              <input id="dl-out" type="text" value={newOutput} onChange={(e) => setNewOutput(e.target.value)} />
            </div>
            <label style={{ display: "flex", gap: "0.5rem", alignItems: "center", fontSize: "0.86rem" }}>
              <input type="checkbox" checked={allowLocal} onChange={(e) => setAllowLocal(e.target.checked)} />
              <span>Allow localhost/private URLs</span>
            </label>

            {inspectRes && inspectRes.ok && (
              <div className={`alert ${inspectRes.storage_plan?.fits === false ? "" : "alert--ok"}`}>
                <strong>{inspectRes.format?.toUpperCase()}</strong>: {inspectRes.entries} entries,{" "}
                <span className="measured">{fmtBytes(inspectRes.compressed_bytes)}</span> compressed,{" "}
                <span className="measured">{fmtBytes(inspectRes.uncompressed_bytes)}</span> output,{" "}
                <span className="measured">{fmtBytes(inspectRes.metadata_bytes_transferred)}</span> metadata probed.
                {inspectRes.has_encryption && " (Encrypted entries unsupported)"}
              </div>
            )}
            {inspectRes && !inspectRes.ok && (
              <div className="alert">{inspectRes.error || "Inspection failed"}</div>
            )}

            <div style={{ display: "flex", justifyContent: "flex-end", gap: "0.5rem" }}>
              <button className="btn" onClick={handleAnalyze} disabled={!newUrl.trim() || inspecting}>
                {inspecting ? "Analyzing..." : "Analyze"}
              </button>
              <button className="btn btn--primary" onClick={handleStart} disabled={!newUrl.trim() || starting}>
                {starting ? "Starting..." : "Start Extraction"}
              </button>
            </div>
          </div>
        </div>
      )}

      {replaceTarget && (
        <div className="modal-backdrop" role="dialog" aria-modal="true" aria-label="Replace URL">
          <div className="modal">
            <div style={{ display: "flex", justifyContent: "space-between", alignItems: "center" }}>
              <h2>Replace Expired URL</h2>
              <button className="btn btn--ghost" onClick={() => setReplaceTarget(null)} aria-label="Close">
                <X size={16} />
              </button>
            </div>
            <p style={{ margin: 0, color: "var(--color-muted)", fontSize: "0.88rem" }}>
              Verified files are preserved. AUE checks the new URL's Central Directory fingerprint before resuming.
            </p>
            <div className="field">
              <label htmlFor="rep-url">Fresh authorized URL</label>
              <input id="rep-url" type="url" value={replaceUrlVal} onChange={(e) => setReplaceUrlVal(e.target.value)} />
            </div>
            {replaceMsg && <div className="alert alert--amber">{replaceMsg}</div>}
            <div style={{ display: "flex", justifyContent: "flex-end", gap: "0.5rem" }}>
              <button className="btn" onClick={() => setReplaceTarget(null)}>Cancel</button>
              <button className="btn btn--primary" onClick={handleReplaceUrl} disabled={!replaceUrlVal.trim()}>
                Verify &amp; Resume
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
}
