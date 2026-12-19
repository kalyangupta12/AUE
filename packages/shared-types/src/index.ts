export type ExtractionMode =
  | "range_direct"
  | "sequential_stream"
  | "download_then_extract";

export type JobState =
  | "queued"
  | "connecting"
  | "inspecting"
  | "checking_existing"
  | "downloading"
  | "decompressing"
  | "writing"
  | "verifying"
  | "retrying"
  | "waiting_for_server"
  | "waiting_for_network"
  | "waiting_for_fresh_url"
  | "paused"
  | "storage_blocked"
  | "canceled"
  | "failed"
  | "completed";

export type EntryType = "file" | "directory" | "rejected_link" | "unsafe";

export type EntryStatus =
  | "pending"
  | "staging"
  | "verifying"
  | "committed"
  | "reused"
  | "skipped"
  | "failed"
  | "rejected";

export type TypedErrorCode =
  | "invalid_url"
  | "auth_required_or_expired"
  | "unsupported_format"
  | "unsupported_codec"
  | "malformed_zip"
  | "range_not_supported"
  | "wrong_range_response"
  | "timeout_or_stall"
  | "truncated_decoder"
  | "crc_mismatch"
  | "size_mismatch"
  | "resource_changed"
  | "insufficient_disk"
  | "unsafe_path_or_collision"
  | "permission_denied"
  | "canceled"
  | "database_corruption"
  | "owner_lock_held"
  | "internal";

export interface TelemetrySnapshot {
  jobId: string;
  sampledAtMs: number;
  state: JobState;
  networkState: "idle" | "active" | "waiting" | "backoff" | "error";
  decoderState: "idle" | "active" | "error";
  diskState: "idle" | "writing" | "verifying" | "blocked";
  currentEntryPath: string | null;
  currentEntryCompressedBytes: number;
  currentEntryCompressedTotal: number;
  currentEntryOutputBytes: number;
  currentEntryOutputTotal: number;
  netPayloadSessionBytes: number;
  netPayloadLifetimeBytes: number;
  netUsefulCompressedBytes: number;
  remainingUsefulCompressedBytes: number | null;
  outputWrittenBytes: number;
  verifiedBytes: number;
  reusedBytes: number;
  completedEntries: number;
  selectedEntries: number;
  retriesCount: number;
  networkSpeedBps: number;
  averageThroughputBps: number;
  extractionSpeedBps: number;
  diskSpeedBps: number;
  etaSeconds: number | null;
  etaState: "ready" | "estimating" | "unavailable";
  elapsedSeconds: number;
  lastProgressAtMs: number | null;
  freeDiskBytes: number | null;
  estimatedPeakTempAvoidedBytes: number | null;
}

export interface JobSummary {
  id: string;
  label: string;
  redactedSource: string;
  destinationDir: string;
  mode: ExtractionMode;
  state: JobState;
  priority: number;
  compressedTotalBytes: number | null;
  uncompressedTotalBytes: number | null;
  selectedEntries: number;
  completedEntries: number;
  verifiedBytes: number;
  reusedBytes: number;
  errorCode: TypedErrorCode | null;
  errorMessage: string | null;
  createdAtMs: number;
  updatedAtMs: number;
  lastProgressAtMs: number | null;
}
