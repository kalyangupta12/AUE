//! Monotonic, rolling progress, throughput, and ETA estimator.
//! Separately tracks:
//! - compressed network payload received (session & lifetime, incl. metadata/retries)
//! - useful compressed work completed & remaining (rolls back unverified entry bytes on retry)
//! - output written, committed/verified, and reused bytes
//! Never resets across file transitions (Regressions C, D, F).

use crate::state::JobState;
use serde::{Deserialize, Serialize};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub job_id: String,
    pub sampled_at_ms: i64,
    pub state: JobState,
    pub network_state: String,
    pub decoder_state: String,
    pub disk_state: String,
    pub current_entry_path: Option<String>,
    pub current_entry_compressed_bytes: u64,
    pub current_entry_compressed_total: u64,
    pub current_entry_output_bytes: u64,
    pub current_entry_output_total: u64,
    pub net_payload_session_bytes: u64,
    pub net_payload_lifetime_bytes: u64,
    pub net_useful_compressed_bytes: u64,
    pub remaining_useful_compressed_bytes: Option<u64>,
    pub output_written_bytes: u64,
    pub verified_bytes: u64,
    pub reused_bytes: u64,
    pub completed_entries: u64,
    pub selected_entries: u64,
    pub retries_count: u64,
    pub network_speed_bps: f64,
    pub average_throughput_bps: f64,
    pub extraction_speed_bps: f64,
    pub disk_speed_bps: f64,
    pub eta_seconds: Option<u64>,
    pub eta_state: String, // "ready" | "estimating" | "unavailable"
    pub elapsed_seconds: f64,
    pub last_progress_at_ms: Option<i64>,
    pub free_disk_bytes: Option<u64>,
    pub estimated_peak_temp_avoided_bytes: Option<u64>,
}

pub struct MetricsTracker {
    job_id: String,
    started_at: Instant,
    last_sample_at: Instant,
    last_sample_net_session: u64,
    last_sample_output: u64,
    ema_net_bps: f64,
    ema_out_bps: f64,
    pub state: JobState,
    pub network_state: String,
    pub decoder_state: String,
    pub disk_state: String,
    pub current_entry_path: Option<String>,
    pub current_entry_compressed_bytes: u64,
    pub current_entry_compressed_total: u64,
    pub current_entry_output_bytes: u64,
    pub current_entry_output_total: u64,
    pub net_payload_session_bytes: u64,
    pub net_payload_lifetime_bytes: u64,
    pub net_useful_compressed_committed: u64,
    pub selected_compressed_total: Option<u64>,
    pub output_written_bytes: u64,
    pub verified_bytes: u64,
    pub reused_bytes: u64,
    pub completed_entries: u64,
    pub selected_entries: u64,
    pub retries_count: u64,
    pub last_progress_at_ms: Option<i64>,
    pub free_disk_bytes: Option<u64>,
    pub estimated_peak_temp_avoided_bytes: Option<u64>,
}

impl MetricsTracker {
    pub fn new(
        job_id: impl Into<String>,
        lifetime_net_seed: u64,
        verified_seed: u64,
        reused_seed: u64,
    ) -> Self {
        let now = Instant::now();
        Self {
            job_id: job_id.into(),
            started_at: now,
            last_sample_at: now,
            last_sample_net_session: 0,
            last_sample_output: 0,
            ema_net_bps: 0.0,
            ema_out_bps: 0.0,
            state: JobState::Queued,
            network_state: "idle".into(),
            decoder_state: "idle".into(),
            disk_state: "idle".into(),
            current_entry_path: None,
            current_entry_compressed_bytes: 0,
            current_entry_compressed_total: 0,
            current_entry_output_bytes: 0,
            current_entry_output_total: 0,
            net_payload_session_bytes: 0,
            net_payload_lifetime_bytes: lifetime_net_seed,
            net_useful_compressed_committed: 0,
            selected_compressed_total: None,
            output_written_bytes: verified_seed.saturating_add(reused_seed),
            verified_bytes: verified_seed,
            reused_bytes: reused_seed,
            completed_entries: 0,
            selected_entries: 0,
            retries_count: 0,
            last_progress_at_ms: None,
            free_disk_bytes: None,
            estimated_peak_temp_avoided_bytes: None,
        }
    }

    /// Record raw HTTP payload bytes immediately as chunks arrive (before decompression).
    pub fn add_network_chunk(&mut self, bytes: u64, is_entry_payload: bool) {
        self.net_payload_session_bytes = self.net_payload_session_bytes.saturating_add(bytes);
        self.net_payload_lifetime_bytes = self.net_payload_lifetime_bytes.saturating_add(bytes);
        if is_entry_payload {
            self.current_entry_compressed_bytes = self
                .current_entry_compressed_bytes
                .saturating_add(bytes)
                .min(
                    self.current_entry_compressed_total
                        .max(self.current_entry_compressed_bytes + bytes),
                );
        }
        if bytes > 0 {
            self.network_state = "active".into();
            self.last_progress_at_ms = Some(now_ms());
        }
    }

    /// Record decompressed bytes written to staging for the active entry.
    pub fn add_output_chunk(&mut self, bytes: u64) {
        self.output_written_bytes = self.output_written_bytes.saturating_add(bytes);
        self.current_entry_output_bytes = self.current_entry_output_bytes.saturating_add(bytes);
        if bytes > 0 {
            self.disk_state = "writing".into();
            self.last_progress_at_ms = Some(now_ms());
        }
    }

    /// Begin tracking a new archive entry without resetting job-level totals.
    pub fn begin_entry(
        &mut self,
        path: impl Into<String>,
        compressed_total: u64,
        output_total: u64,
    ) {
        self.current_entry_path = Some(path.into());
        self.current_entry_compressed_bytes = 0;
        self.current_entry_compressed_total = compressed_total;
        self.current_entry_output_bytes = 0;
        self.current_entry_output_total = output_total;
    }

    /// Roll back unverified active entry progress on retry while preserving lifetime network bytes.
    pub fn rollback_current_entry(&mut self) {
        self.output_written_bytes = self
            .output_written_bytes
            .saturating_sub(self.current_entry_output_bytes);
        self.current_entry_compressed_bytes = 0;
        self.current_entry_output_bytes = 0;
        self.retries_count = self.retries_count.saturating_add(1);
    }

    /// Commit verified entry metrics atomically.
    pub fn commit_entry(&mut self, compressed_size: u64, uncompressed_size: u64, reused: bool) {
        self.net_useful_compressed_committed = self
            .net_useful_compressed_committed
            .saturating_add(compressed_size);
        if reused {
            self.reused_bytes = self.reused_bytes.saturating_add(uncompressed_size);
        } else {
            self.verified_bytes = self.verified_bytes.saturating_add(uncompressed_size);
        }
        self.completed_entries = self.completed_entries.saturating_add(1);
        self.current_entry_compressed_bytes = 0;
        self.current_entry_output_bytes = 0;
        self.current_entry_compressed_total = 0;
        self.current_entry_output_total = 0;
        self.last_progress_at_ms = Some(now_ms());
    }

    /// Produce a throttled point-in-time snapshot using EMA smoothing.
    pub fn snapshot(&mut self) -> TelemetrySnapshot {
        let now = Instant::now();
        let dt = now.duration_since(self.last_sample_at).as_secs_f64();
        let elapsed = now.duration_since(self.started_at).as_secs_f64().max(0.001);

        if dt >= 0.1 {
            let d_net = self
                .net_payload_session_bytes
                .saturating_sub(self.last_sample_net_session) as f64;
            let d_out = self
                .output_written_bytes
                .saturating_sub(self.last_sample_output) as f64;
            let inst_net = d_net / dt;
            let inst_out = d_out / dt;
            let alpha = 0.35;
            self.ema_net_bps = if self.ema_net_bps == 0.0 {
                inst_net
            } else {
                alpha * inst_net + (1.0 - alpha) * self.ema_net_bps
            };
            self.ema_out_bps = if self.ema_out_bps == 0.0 {
                inst_out
            } else {
                alpha * inst_out + (1.0 - alpha) * self.ema_out_bps
            };
            self.last_sample_at = now;
            self.last_sample_net_session = self.net_payload_session_bytes;
            self.last_sample_output = self.output_written_bytes;
        }

        let useful_total = self.net_useful_compressed_committed.saturating_add(
            self.current_entry_compressed_bytes
                .min(self.current_entry_compressed_total),
        );
        let remaining = self
            .selected_compressed_total
            .map(|t| t.saturating_sub(useful_total));

        let avg_bps = self.net_payload_session_bytes as f64 / elapsed;
        let (eta_seconds, eta_state) = match remaining {
            Some(0) => (Some(0), "ready".to_string()),
            Some(rem) if self.ema_net_bps > 128.0 && elapsed >= 0.25 => {
                let secs = (rem as f64 / self.ema_net_bps).ceil() as u64;
                (Some(secs), "ready".to_string())
            }
            Some(_)
                if self.state == JobState::Paused || self.state == JobState::WaitingForFreshUrl =>
            {
                (None, "unavailable".to_string())
            }
            Some(_) => (None, "estimating".to_string()),
            None => (None, "unavailable".to_string()),
        };

        TelemetrySnapshot {
            job_id: self.job_id.clone(),
            sampled_at_ms: now_ms(),
            state: self.state,
            network_state: self.network_state.clone(),
            decoder_state: self.decoder_state.clone(),
            disk_state: self.disk_state.clone(),
            current_entry_path: self.current_entry_path.clone(),
            current_entry_compressed_bytes: self.current_entry_compressed_bytes,
            current_entry_compressed_total: self.current_entry_compressed_total,
            current_entry_output_bytes: self.current_entry_output_bytes,
            current_entry_output_total: self.current_entry_output_total,
            net_payload_session_bytes: self.net_payload_session_bytes,
            net_payload_lifetime_bytes: self.net_payload_lifetime_bytes,
            net_useful_compressed_bytes: useful_total,
            remaining_useful_compressed_bytes: remaining,
            output_written_bytes: self.output_written_bytes,
            verified_bytes: self.verified_bytes,
            reused_bytes: self.reused_bytes,
            completed_entries: self.completed_entries,
            selected_entries: self.selected_entries,
            retries_count: self.retries_count,
            network_speed_bps: self.ema_net_bps,
            average_throughput_bps: avg_bps,
            extraction_speed_bps: self.ema_out_bps,
            disk_speed_bps: self.ema_out_bps,
            eta_seconds,
            eta_state,
            elapsed_seconds: elapsed,
            last_progress_at_ms: self.last_progress_at_ms,
            free_disk_bytes: self.free_disk_bytes,
            estimated_peak_temp_avoided_bytes: self.estimated_peak_temp_avoided_bytes,
        }
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regression_d_and_f_metrics_persist_across_entries_and_rollback() {
        let mut m = MetricsTracker::new("job-1", 0, 0, 0);
        m.selected_entries = 2;
        m.selected_compressed_total = Some(1000);
        m.state = JobState::Downloading;

        m.begin_entry("a.bin", 400, 800);
        m.add_network_chunk(400, true);
        m.add_output_chunk(800);
        m.commit_entry(400, 800, false);

        m.begin_entry("b.bin", 600, 1200);
        m.add_network_chunk(200, true);
        m.add_output_chunk(300);

        let snap = m.snapshot();
        // Useful compressed includes committed (400) + active (200) = 600, remaining = 400
        assert_eq!(snap.net_useful_compressed_bytes, 600);
        assert_eq!(snap.remaining_useful_compressed_bytes, Some(400));
        assert_eq!(snap.verified_bytes, 800);

        // Retry rolls back active entry only, lifetime network stays 600
        m.rollback_current_entry();
        let snap2 = m.snapshot();
        assert_eq!(snap2.net_payload_lifetime_bytes, 600);
        assert_eq!(snap2.net_useful_compressed_bytes, 400);
        assert_eq!(snap2.remaining_useful_compressed_bytes, Some(600));
        assert_eq!(snap2.output_written_bytes, 800);
        assert_eq!(snap2.retries_count, 1);
    }
}
