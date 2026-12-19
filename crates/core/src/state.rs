//! Canonical job state machine (17 states) and typed error classification.

use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Connecting,
    Inspecting,
    CheckingExisting,
    Downloading,
    Decompressing,
    Writing,
    Verifying,
    Retrying,
    WaitingForServer,
    WaitingForNetwork,
    WaitingForFreshUrl,
    Paused,
    StorageBlocked,
    Canceled,
    Failed,
    Completed,
}

impl JobState {
    pub fn as_str(&self) -> &'static str {
        match self {
            JobState::Queued => "queued",
            JobState::Connecting => "connecting",
            JobState::Inspecting => "inspecting",
            JobState::CheckingExisting => "checking_existing",
            JobState::Downloading => "downloading",
            JobState::Decompressing => "decompressing",
            JobState::Writing => "writing",
            JobState::Verifying => "verifying",
            JobState::Retrying => "retrying",
            JobState::WaitingForServer => "waiting_for_server",
            JobState::WaitingForNetwork => "waiting_for_network",
            JobState::WaitingForFreshUrl => "waiting_for_fresh_url",
            JobState::Paused => "paused",
            JobState::StorageBlocked => "storage_blocked",
            JobState::Canceled => "canceled",
            JobState::Failed => "failed",
            JobState::Completed => "completed",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "queued" => JobState::Queued,
            "connecting" => JobState::Connecting,
            "inspecting" => JobState::Inspecting,
            "checking_existing" => JobState::CheckingExisting,
            "downloading" => JobState::Downloading,
            "decompressing" => JobState::Decompressing,
            "writing" => JobState::Writing,
            "verifying" => JobState::Verifying,
            "retrying" => JobState::Retrying,
            "waiting_for_server" => JobState::WaitingForServer,
            "waiting_for_network" => JobState::WaitingForNetwork,
            "waiting_for_fresh_url" => JobState::WaitingForFreshUrl,
            "paused" => JobState::Paused,
            "storage_blocked" => JobState::StorageBlocked,
            "canceled" => JobState::Canceled,
            "failed" => JobState::Failed,
            "completed" => JobState::Completed,
            _ => JobState::Failed,
        }
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobState::Canceled | JobState::Failed | JobState::Completed
        )
    }

    pub fn can_transition_to(&self, next: JobState) -> bool {
        if *self == next {
            return true;
        }
        use JobState::*;
        match (*self, next) {
            (Queued, Connecting | Paused | Canceled | Failed) => true,
            (
                Connecting,
                Inspecting | Paused | Retrying | WaitingForFreshUrl | Failed | Canceled,
            ) => true,
            (
                Inspecting,
                CheckingExisting | Paused | Retrying | WaitingForFreshUrl | StorageBlocked | Failed
                | Canceled,
            ) => true,
            (
                CheckingExisting,
                Downloading | Verifying | Completed | Paused | StorageBlocked | Failed | Canceled,
            ) => true,
            (
                Downloading,
                Decompressing | Writing | Verifying | Retrying | WaitingForServer
                | WaitingForNetwork | WaitingForFreshUrl | Paused | StorageBlocked | Failed
                | Canceled,
            ) => true,
            (
                Decompressing,
                Writing | Verifying | Downloading | Retrying | Paused | StorageBlocked | Failed
                | Canceled,
            ) => true,
            (
                Writing,
                Verifying | Downloading | Decompressing | Paused | StorageBlocked | Failed
                | Canceled,
            ) => true,
            (
                Verifying,
                Downloading | Completed | Retrying | Paused | StorageBlocked | Failed | Canceled,
            ) => true,
            (
                Retrying,
                Downloading | Inspecting | Connecting | WaitingForServer | WaitingForNetwork
                | WaitingForFreshUrl | Paused | Failed | Canceled,
            ) => true,
            (WaitingForServer, Downloading | Retrying | Paused | Failed | Canceled) => true,
            (WaitingForNetwork, Downloading | Retrying | Paused | Failed | Canceled) => true,
            (WaitingForFreshUrl, Inspecting | Paused | Failed | Canceled) => true,
            (Paused, Queued | CheckingExisting | Canceled) => true,
            (StorageBlocked, CheckingExisting | Paused | Canceled | Failed) => true,
            (Failed, Queued | CheckingExisting | WaitingForFreshUrl | Canceled) => true,
            _ => false,
        }
    }
}

impl fmt::Display for JobState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TypedErrorCode {
    InvalidUrl,
    AuthRequiredOrExpired,
    UnsupportedFormat,
    UnsupportedCodec,
    MalformedZip,
    RangeNotSupported,
    WrongRangeResponse,
    TimeoutOrStall,
    TruncatedDecoder,
    CrcMismatch,
    SizeMismatch,
    ResourceChanged,
    InsufficientDisk,
    UnsafePathOrCollision,
    PermissionDenied,
    Canceled,
    DatabaseCorruption,
    OwnerLockHeld,
    Internal,
}

impl TypedErrorCode {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::InvalidUrl => "invalid_url",
            Self::AuthRequiredOrExpired => "auth_required_or_expired",
            Self::UnsupportedFormat => "unsupported_format",
            Self::UnsupportedCodec => "unsupported_codec",
            Self::MalformedZip => "malformed_zip",
            Self::RangeNotSupported => "range_not_supported",
            Self::WrongRangeResponse => "wrong_range_response",
            Self::TimeoutOrStall => "timeout_or_stall",
            Self::TruncatedDecoder => "truncated_decoder",
            Self::CrcMismatch => "crc_mismatch",
            Self::SizeMismatch => "size_mismatch",
            Self::ResourceChanged => "resource_changed",
            Self::InsufficientDisk => "insufficient_disk",
            Self::UnsafePathOrCollision => "unsafe_path_or_collision",
            Self::PermissionDenied => "permission_denied",
            Self::Canceled => "canceled",
            Self::DatabaseCorruption => "database_corruption",
            Self::OwnerLockHeld => "owner_lock_held",
            Self::Internal => "internal",
        }
    }

    pub fn recovery_hint(&self) -> &'static str {
        match self {
            Self::InvalidUrl => "Verify the URL uses http:// or https:// and includes a valid host.",
            Self::AuthRequiredOrExpired => "The link may have expired or requires auth. Run `aue replace-url <JOB_ID>` with a fresh authorized URL; verified files are safe.",
            Self::RangeNotSupported => "The server ignored HTTP Range requests. Avoid automatic full download; confirm Mode C only if free space fits compressed + extracted + overhead.",
            Self::WrongRangeResponse => "The origin returned malformed or mismatched byte ranges. Verify proxy/CDN configuration or switch to a compliant mirror.",
            Self::TruncatedDecoder => "The compressed stream ended unexpectedly. AUE aborted immediately to avoid wasting bandwidth. Retry the entry.",
            Self::CrcMismatch | Self::SizeMismatch => "Extracted bytes did not match archive checksum/length. Retry the entry; if persistent, the source archive may be corrupt.",
            Self::ResourceChanged => "The remote archive identity changed (ETag/length/Central Directory). Do not mix archive versions; inspect fresh URL or start a new job.",
            Self::InsufficientDisk => "Free up disk space or choose another destination/external drive, then resume.",
            Self::UnsafePathOrCollision => "Archive contains traversal, symlink, reserved name, or colliding paths. Extraction stopped safely.",
            Self::OwnerLockHeld => "Another AUE process currently owns this job or destination directory.",
            Self::PermissionDenied => "Check folder write permissions or choose a user-writable directory.",
            Self::Canceled => "Job canceled cleanly.",
            _ => "Inspect sanitized diagnostic details and retry if transient.",
        }
    }
}
