#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use aue_core::{
    extract_remote_zip, inspect_remote_zip, Db, ExtractOptions, JobRecord, TelemetrySnapshot,
};
use aue_storage::available_space_bytes;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tauri::{AppHandle, Emitter, State};
use uuid::Uuid;

struct AppState {
    db_path: PathBuf,
    cancels: Mutex<HashMap<String, Arc<AtomicBool>>>,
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

#[derive(Serialize)]
struct DoctorResponse {
    ok: bool,
    version: String,
    codecs: Vec<String>,
    db_path: String,
    free_bytes: u64,
    free_gib: f64,
    free_gb: f64,
    mode: String,
}

#[tauri::command]
fn aue_doctor(state: State<'_, AppState>, path: Option<String>) -> Result<DoctorResponse, String> {
    let probe = path
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::var("USERPROFILE")
                .map(PathBuf::from)
                .unwrap_or_else(|_| PathBuf::from("."))
        });
    let free = available_space_bytes(&probe).map_err(|e| e.to_string())?;
    Ok(DoctorResponse {
        ok: true,
        version: env!("CARGO_PKG_VERSION").to_string(),
        codecs: vec![
            "stored(0)".into(),
            "deflate(8)".into(),
            "zstd(93)".into(),
        ],
        db_path: state.db_path.display().to_string(),
        free_bytes: free,
        free_gib: (free as f64) / (1024.0 * 1024.0 * 1024.0),
        free_gb: (free as f64) / 1_000_000_000.0,
        mode: "native-tauri-v2".into(),
    })
}

#[tauri::command]
fn aue_list_jobs(state: State<'_, AppState>) -> Result<Vec<JobRecord>, String> {
    let db = Db::open(&state.db_path).map_err(|e| e.to_string())?;
    db.list_jobs().map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct InspectResponse {
    ok: bool,
    format: String,
    compressed_bytes: u64,
    uncompressed_bytes: u64,
    entries: usize,
    metadata_bytes_transferred: u64,
    has_encryption: bool,
    has_unsupported_method: bool,
    has_symlinks: bool,
    manifest_fingerprint: String,
    storage_plan: Option<aue_storage::StoragePlan>,
}

#[tauri::command]
async fn aue_inspect(
    url: String,
    output: Option<String>,
    allow_local: bool,
) -> Result<InspectResponse, String> {
    let out_path = output
        .filter(|p| !p.trim().is_empty())
        .map(PathBuf::from);
    let res = inspect_remote_zip(&url, out_path.as_deref(), allow_local, None, None)
        .await
        .map_err(|e| format!("{} — {}", e, e.code().recovery_hint()))?;
    Ok(InspectResponse {
        ok: true,
        format: if res.manifest.is_zip64 {
            "zip64".into()
        } else {
            "zip".into()
        },
        compressed_bytes: res.manifest.content_length,
        uncompressed_bytes: res.manifest.total_uncompressed_bytes,
        entries: res.manifest.total_entries,
        metadata_bytes_transferred: res.metadata_bytes_transferred,
        has_encryption: res.manifest.has_encryption,
        has_unsupported_method: res.manifest.has_unsupported_method,
        has_symlinks: res.manifest.has_symlinks,
        manifest_fingerprint: res.manifest.cd_fingerprint_sha256,
        storage_plan: res.storage_plan,
    })
}

#[tauri::command]
async fn aue_start_extract(
    app: AppHandle,
    state: State<'_, AppState>,
    url: String,
    output: String,
    allow_local: bool,
    job_id: Option<String>,
) -> Result<String, String> {
    let id = job_id
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| Uuid::new_v4().to_string());
    let cancel = Arc::new(AtomicBool::new(false));
    {
        let mut map = state.cancels.lock().map_err(|e| e.to_string())?;
        map.insert(id.clone(), cancel.clone());
    }

    let db_path = state.db_path.clone();
    let job_key = id.clone();
    let dest = PathBuf::from(output);

    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(e) => {
                let _ = app.emit(
                    "aue://error",
                    serde_json::json!({ "jobId": job_key, "error": e.to_string() }),
                );
                return;
            }
        };
        rt.block_on(async move {
            let Ok(db) = Db::open(&db_path) else {
                let _ = app.emit(
                    "aue://error",
                    serde_json::json!({ "jobId": job_key, "error": "Failed to open SQLite database" }),
                );
                return;
            };
            let app_for_cb = app.clone();
            let res = extract_remote_zip(
                &url,
                &dest,
                &db,
                ExtractOptions {
                    allow_local,
                    max_retries: 3,
                    safety_reserve_bytes: 64 * 1024 * 1024,
                    job_id: Some(job_key.clone()),
                    ..ExtractOptions::default()
                },
                cancel,
                move |snap: &TelemetrySnapshot| {
                    let _ = app_for_cb.emit("aue://telemetry", snap);
                },
            )
            .await;
            if let Err(err) = res {
                let _ = app.emit(
                    "aue://error",
                    serde_json::json!({ "jobId": job_key, "error": err.to_string() }),
                );
            }
        });
    });

    Ok(id)
}

#[tauri::command]
fn aue_cancel_job(state: State<'_, AppState>, job_id: String) -> Result<bool, String> {
    let map = state.cancels.lock().map_err(|e| e.to_string())?;
    if let Some(flag) = map.get(&job_id) {
        flag.store(true, Ordering::Relaxed);
        return Ok(true);
    }
    Ok(false)
}

fn main() {
    let db_path = default_db_path();
    let app_state = AppState {
        db_path,
        cancels: Mutex::new(HashMap::new()),
    };

    tauri::Builder::default()
        .manage(app_state)
        .invoke_handler(tauri::generate_handler![
            aue_doctor,
            aue_list_jobs,
            aue_inspect,
            aue_start_extract,
            aue_cancel_job,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AUE Desktop");
}
