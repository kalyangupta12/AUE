use aue_archive::{
    build_synthetic_zip, SyntheticEntry, METHOD_DEFLATE, METHOD_STORED, METHOD_ZSTD,
};
use aue_core::{extract_remote_zip, inspect_remote_zip, Db, ExtractOptions, TelemetrySnapshot};
use aue_storage::available_space_bytes;
use clap::{Parser, Subcommand};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

#[derive(Parser)]
#[command(
    name = "aue",
    version,
    about = "AUE (Airborne Unpacking Engine) — Unpack before it lands."
)]
struct Cli {
    /// Emit machine-readable JSON output
    #[arg(long, global = true)]
    json: bool,

    /// Disable live progress redraw (safe for logs/CI)
    #[arg(long, global = true)]
    no_progress: bool,

    /// Path to local SQLite state database
    #[arg(long, global = true)]
    db: Option<PathBuf>,

    /// Explicitly allow localhost/private-network URLs (for local testing only)
    #[arg(long, global = true)]
    allow_local: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Probe HTTP Range support and inspect remote ZIP/ZIP64 manifest without downloading archive payload
    Inspect {
        url: String,
        #[arg(long, short)]
        output: Option<PathBuf>,
    },
    /// Extract a remote ZIP/ZIP64 archive directly (Mode A) in foreground
    Extract {
        url: String,
        #[arg(long, short)]
        output: PathBuf,
        #[arg(long)]
        job_id: Option<String>,
        #[arg(long, default_value_t = 3)]
        max_retries: u32,
    },
    /// Resume an existing job with the same or fresh authorized URL (verified against manifest fingerprint)
    ReplaceUrl {
        job_id: String,
        url: String,
        #[arg(long, short)]
        output: PathBuf,
    },
    /// List persisted jobs in the local SQLite database
    List,
    /// Show status and metadata for a job
    Status { job_id: String },
    /// Check local environment, codecs, and available disk space
    Doctor {
        #[arg(long, short)]
        path: Option<PathBuf>,
    },
    /// Generate a synthetic test ZIP/ZIP64 archive containing Stored (0), Deflate (8), and Zstandard (93)
    MakeFixture {
        #[arg(long, short)]
        out: PathBuf,
        #[arg(long)]
        zip64: bool,
        #[arg(long, default_value_t = 5)]
        scale: usize,
    },
}

fn default_db_path() -> PathBuf {
    if let Ok(app) = std::env::var("LOCALAPPDATA") {
        PathBuf::from(app).join("AUE").join("aue.sqlite")
    } else if let Ok(home) = std::env::var("HOME") {
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("aue")
            .join("aue.sqlite")
    } else {
        PathBuf::from("aue.sqlite")
    }
}

fn fmt_bytes_iec(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    const MIB: f64 = KIB * 1024.0;
    const GIB: f64 = MIB * 1024.0;
    let b = bytes as f64;
    if b >= GIB {
        format!("{:.2} GiB", b / GIB)
    } else if b >= MIB {
        format!("{:.2} MiB", b / MIB)
    } else if b >= KIB {
        format!("{:.1} KiB", b / KIB)
    } else {
        format!("{bytes} B")
    }
}

fn fmt_bytes_si(bytes: u64) -> String {
    const KB: f64 = 1000.0;
    const MB: f64 = KB * 1000.0;
    const GB: f64 = MB * 1000.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

fn render_telemetry(snap: &TelemetrySnapshot, is_tty: bool, no_progress: bool, json: bool) {
    if json {
        if let Ok(line) = serde_json::to_string(snap) {
            println!("{line}");
        }
        return;
    }
    if no_progress {
        return;
    }
    let eta = match snap.eta_seconds {
        Some(s) => format!("{s}s"),
        None => snap.eta_state.clone(),
    };
    let speed = format!("{:.2} MiB/s", snap.network_speed_bps / (1024.0 * 1024.0));
    let file = snap.current_entry_path.as_deref().unwrap_or("-");
    let line = format!(
        "[{:?}] {}/{} files | {} net ({}) | {} verified | {} reused | ETA {} | {}",
        snap.state,
        snap.completed_entries,
        snap.selected_entries,
        fmt_bytes_iec(snap.net_payload_lifetime_bytes),
        speed,
        fmt_bytes_iec(snap.verified_bytes),
        fmt_bytes_iec(snap.reused_bytes),
        eta,
        file
    );
    if is_tty {
        print!("\r\x1b[2K{line}");
        let _ = io::stdout().flush();
    } else {
        println!("{line}");
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let db_path = cli.db.unwrap_or_else(default_db_path);
    let is_tty = io::stdout().is_terminal();

    let Some(command) = cli.command else {
        if let Err(msg) = run_interactive(&db_path, cli.allow_local).await {
            eprintln!("error: {msg}");
            pause_before_exit();
            std::process::exit(1);
        }
        return;
    };

    let exit_code = match run(
        command,
        &db_path,
        cli.allow_local,
        cli.json,
        cli.no_progress,
        is_tty,
    )
    .await
    {
        Ok(code) => code,
        Err(msg) => {
            if cli.json {
                println!("{}", serde_json::json!({ "ok": false, "error": msg }));
            } else {
                eprintln!("error: {msg}");
            }
            1
        }
    };
    std::process::exit(exit_code);
}

fn prompt_line(label: &str) -> String {
    print!("{label}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let _ = io::stdin().read_line(&mut line);
    line.trim().to_string()
}

fn pause_before_exit() {
    let _ = prompt_line("\nPress Enter to close...");
}

async fn run_interactive(db_path: &Path, default_allow_local: bool) -> Result<(), String> {
    println!("=============================================================");
    println!(
        "  AUE v{} — Airborne Unpacking Engine",
        env!("CARGO_PKG_VERSION")
    );
    println!("  Unpack before it lands. (CLI & Interactive Console)");
    println!("=============================================================");
    println!("Note: This executable is a command-line tool (no GUI window).");
    println!("Supported codecs: Stored (0), Deflate (8), Zstandard (93).");
    if let Ok(free) = available_space_bytes(Path::new(".")) {
        println!(
            "Free space here:  {} ({})",
            fmt_bytes_iec(free),
            fmt_bytes_si(free)
        );
    }
    println!("State database:   {}", db_path.display());
    println!();

    loop {
        println!("Choose an action:");
        println!("  [1] Check system (doctor)");
        println!("  [2] Inspect a remote ZIP/ZIP64 URL");
        println!("  [3] Extract a remote ZIP/ZIP64 URL to a folder");
        println!("  [4] List saved jobs");
        println!("  [5] Show CLI help / examples");
        println!("  [0] Exit");

        let choice = prompt_line("> ");
        println!();

        match choice.as_str() {
            "1" => {
                if let Err(e) = run(
                    Commands::Doctor { path: None },
                    db_path,
                    default_allow_local,
                    false,
                    false,
                    true,
                )
                .await
                {
                    eprintln!("error: {e}");
                }
            }
            "2" => {
                let url = prompt_line("Remote ZIP URL: ");
                if url.is_empty() {
                    println!("Canceled (empty URL).");
                } else if let Err(e) = run(
                    Commands::Inspect { url, output: None },
                    db_path,
                    default_allow_local,
                    false,
                    false,
                    true,
                )
                .await
                {
                    eprintln!("error: {e}");
                }
            }
            "3" => {
                let url = prompt_line("Remote ZIP URL: ");
                let out_str = prompt_line("Output folder (e.g. .\\unpacked): ");
                if url.is_empty() || out_str.is_empty() {
                    println!("Canceled (URL and output folder required).");
                } else if let Err(e) = run(
                    Commands::Extract {
                        url,
                        output: PathBuf::from(out_str),
                        job_id: None,
                        max_retries: 3,
                    },
                    db_path,
                    default_allow_local,
                    false,
                    false,
                    true,
                )
                .await
                {
                    eprintln!("error: {e}");
                }
            }
            "4" => {
                if let Err(e) = run(
                    Commands::List,
                    db_path,
                    default_allow_local,
                    false,
                    false,
                    true,
                )
                .await
                {
                    eprintln!("error: {e}");
                }
            }
            "5" => {
                println!("Examples (run from PowerShell or Terminal):");
                println!("  aue.exe doctor");
                println!("  aue.exe inspect \"https://example.com/archive.zip\" --output .\\out");
                println!("  aue.exe extract \"https://example.com/archive.zip\" --output .\\out");
                println!("  aue.exe --help");
            }
            "0" | "q" | "Q" | "exit" => break,
            _ => {
                if !io::stdin().is_terminal() {
                    break;
                }
                println!("Please enter 1, 2, 3, 4, 5, or 0.");
            }
        }
        println!();
        if !io::stdin().is_terminal() {
            break;
        }
    }
    Ok(())
}

async fn run(
    cmd: Commands,
    db_path: &Path,
    allow_local: bool,
    json: bool,
    no_progress: bool,
    is_tty: bool,
) -> Result<i32, String> {
    match cmd {
        Commands::Inspect { url, output } => {
            let res = inspect_remote_zip(&url, output.as_deref(), allow_local, None, None)
                .await
                .map_err(|e| format!("{} — {}", e, e.code().recovery_hint()))?;
            if json {
                let payload = serde_json::json!({
                    "ok": true,
                    "format": if res.manifest.is_zip64 { "zip64" } else { "zip" },
                    "compressed_bytes": res.manifest.content_length,
                    "uncompressed_bytes": res.manifest.total_uncompressed_bytes,
                    "entries": res.manifest.total_entries,
                    "metadata_bytes_transferred": res.metadata_bytes_transferred,
                    "etag": res.probe.etag,
                    "has_encryption": res.manifest.has_encryption,
                    "has_unsupported_method": res.manifest.has_unsupported_method,
                    "has_symlinks": res.manifest.has_symlinks,
                    "storage_plan": res.storage_plan,
                    "manifest_fingerprint": res.manifest.cd_fingerprint_sha256,
                });
                println!("{}", serde_json::to_string_pretty(&payload).unwrap());
            } else {
                println!(
                    "Format:          {}",
                    if res.manifest.is_zip64 {
                        "ZIP64"
                    } else {
                        "ZIP"
                    }
                );
                println!(
                    "Archive size:    {} ({})",
                    fmt_bytes_iec(res.manifest.content_length),
                    fmt_bytes_si(res.manifest.content_length)
                );
                println!(
                    "Extracted size:  {} ({})",
                    fmt_bytes_iec(res.manifest.total_uncompressed_bytes),
                    fmt_bytes_si(res.manifest.total_uncompressed_bytes)
                );
                println!("Entries:         {}", res.manifest.total_entries);
                println!(
                    "Metadata read:   {} (no archive payload downloaded)",
                    fmt_bytes_iec(res.metadata_bytes_transferred)
                );
                println!("CD Fingerprint:  {}", res.manifest.cd_fingerprint_sha256);
                if let Some(plan) = res.storage_plan {
                    println!(
                        "Storage (Mode A): {} required vs {} free ({})",
                        fmt_bytes_iec(plan.peak_required_bytes),
                        fmt_bytes_iec(plan.available_bytes),
                        if plan.fits { "FITS" } else { "INSUFFICIENT" }
                    );
                    println!(
                        "Temp avoided:    {} (vs conventional {} peak)",
                        fmt_bytes_iec(plan.estimated_temp_avoided_bytes),
                        fmt_bytes_iec(plan.conventional_peak_bytes)
                    );
                }
            }
            Ok(0)
        }
        Commands::Extract {
            url,
            output,
            job_id,
            max_retries,
        } => {
            let db = Db::open(db_path).map_err(|e| e.to_string())?;
            let cancel = Arc::new(AtomicBool::new(false));
            let c_flag = cancel.clone();
            let _ = ctrlc::set_handler(move || {
                c_flag.store(true, Ordering::Relaxed);
            });
            let snap = extract_remote_zip(
                &url,
                &output,
                &db,
                ExtractOptions {
                    allow_local,
                    max_retries,
                    safety_reserve_bytes: 64 * 1024 * 1024,
                    job_id,
                    ..ExtractOptions::default()
                },
                cancel,
                |s| render_telemetry(s, is_tty, no_progress, json),
            )
            .await
            .map_err(|e| format!("{} — {}", e, e.code().recovery_hint()))?;
            if is_tty && !json && !no_progress {
                println!();
            }
            if !json {
                println!(
                    "Done [{}]: {}/{} entries | net {} | verified {} | reused {} | avoided ~{}",
                    snap.state,
                    snap.completed_entries,
                    snap.selected_entries,
                    fmt_bytes_iec(snap.net_payload_lifetime_bytes),
                    fmt_bytes_iec(snap.verified_bytes),
                    fmt_bytes_iec(snap.reused_bytes),
                    fmt_bytes_iec(snap.estimated_peak_temp_avoided_bytes.unwrap_or(0))
                );
            }
            Ok(0)
        }
        Commands::ReplaceUrl {
            job_id,
            url,
            output,
        } => {
            let db = Db::open(db_path).map_err(|e| e.to_string())?;
            let cancel = Arc::new(AtomicBool::new(false));
            let snap = extract_remote_zip(
                &url,
                &output,
                &db,
                ExtractOptions {
                    allow_local,
                    job_id: Some(job_id),
                    safety_reserve_bytes: 64 * 1024 * 1024,
                    ..ExtractOptions::default()
                },
                cancel,
                |s| render_telemetry(s, is_tty, no_progress, json),
            )
            .await
            .map_err(|e| format!("{} — {}", e, e.code().recovery_hint()))?;
            if is_tty && !json && !no_progress {
                println!();
            }
            if !json {
                println!(
                    "Resumed [{}]: verified {} | reused {}",
                    snap.state,
                    fmt_bytes_iec(snap.verified_bytes),
                    fmt_bytes_iec(snap.reused_bytes)
                );
            }
            Ok(0)
        }
        Commands::List => {
            let db = Db::open(db_path).map_err(|e| e.to_string())?;
            let jobs = db.list_jobs().map_err(|e| e.to_string())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&jobs).unwrap());
            } else if jobs.is_empty() {
                println!("No jobs recorded yet in {}", db_path.display());
            } else {
                for j in jobs {
                    println!(
                        "{} | {} | {}/{} | {} | {}",
                        j.id,
                        j.state,
                        j.completed_entries,
                        j.selected_entries,
                        j.label,
                        j.redacted_source
                    );
                }
            }
            Ok(0)
        }
        Commands::Status { job_id } => {
            let db = Db::open(db_path).map_err(|e| e.to_string())?;
            let job = db.get_job(&job_id).map_err(|e| e.to_string())?;
            if json {
                println!("{}", serde_json::to_string_pretty(&job).unwrap());
            } else {
                println!("Job:       {}", job.id);
                println!("State:     {}", job.state);
                println!("Source:    {}", job.redacted_source);
                println!("Dest:      {}", job.destination_dir);
                println!(
                    "Entries:   {}/{}",
                    job.completed_entries, job.selected_entries
                );
                println!("Verified:  {}", fmt_bytes_iec(job.verified_bytes));
                println!("Reused:    {}", fmt_bytes_iec(job.reused_bytes));
                println!(
                    "Net total: {}",
                    fmt_bytes_iec(job.net_payload_lifetime_bytes)
                );
                if let Some(msg) = job.error_message {
                    println!("Error:     {} ({:?})", msg, job.error_code);
                }
            }
            Ok(0)
        }
        Commands::Doctor { path } => {
            let probe_dir = path.unwrap_or_else(|| PathBuf::from("."));
            let free = available_space_bytes(&probe_dir).map_err(|e| e.to_string())?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "ok": true,
                        "version": env!("CARGO_PKG_VERSION"),
                        "codecs": ["stored(0)", "deflate(8)", "zstd(93)"],
                        "db_path": db_path.display().to_string(),
                        "probe_path": probe_dir.display().to_string(),
                        "free_bytes": free,
                        "free_gib": (free as f64) / (1024.0 * 1024.0 * 1024.0),
                        "free_gb": (free as f64) / 1_000_000_000.0,
                    })
                );
            } else {
                println!(
                    "AUE v{} — Airborne Unpacking Engine",
                    env!("CARGO_PKG_VERSION")
                );
                println!("Codecs:     Stored (0), Deflate (8), Zstandard (93)");
                println!("DB path:    {}", db_path.display());
                println!(
                    "Free space: {} ({}) on {}",
                    fmt_bytes_iec(free),
                    fmt_bytes_si(free),
                    probe_dir.display()
                );
                println!("Lifecycle:  Foreground CLI (single-owner .aue.lock per destination)");
            }
            Ok(0)
        }
        Commands::MakeFixture { out, zip64, scale } => {
            let chunk_base = b"AUE synthetic redistributable archive fixture payload -- Stored/Deflate/ZSTD verification. ";
            let entries = vec![
                SyntheticEntry::dir("assets/"),
                SyntheticEntry::dir("models/"),
                SyntheticEntry::file(
                    "README.txt",
                    b"Synthetic test archive created by `aue make-fixture`.\n".to_vec(),
                    METHOD_STORED,
                ),
                SyntheticEntry::file(
                    "assets/raw_stored.bin",
                    chunk_base.repeat(400 * scale),
                    METHOD_STORED,
                ),
                SyntheticEntry::file(
                    "assets/pack_deflate.dat",
                    chunk_base.repeat(1200 * scale),
                    METHOD_DEFLATE,
                ),
                SyntheticEntry::file(
                    "models/weights_zstd.bin",
                    chunk_base.repeat(2000 * scale),
                    METHOD_ZSTD,
                ),
                SyntheticEntry::file("assets/empty.marker", Vec::new(), METHOD_STORED),
            ];
            let zip = build_synthetic_zip(&entries, zip64);
            if let Some(parent) = out.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            std::fs::write(&out, &zip).map_err(|e| e.to_string())?;
            if json {
                println!(
                    "{}",
                    serde_json::json!({ "ok": true, "path": out.display().to_string(), "bytes": zip.len(), "zip64": zip64 })
                );
            } else {
                println!(
                    "Wrote synthetic {} fixture: {} ({})",
                    if zip64 { "ZIP64" } else { "ZIP" },
                    out.display(),
                    fmt_bytes_iec(zip.len() as u64)
                );
            }
            Ok(0)
        }
    }
}
