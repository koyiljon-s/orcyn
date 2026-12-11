use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::ParseEnumError;

/// Lifecycle of a proof request.
///
/// ```text
/// Waiting → Queued → Assigned → Proving → Fulfilled
///    ▲        │          │
///    │        └──────────┴──→ Failed
///    └──────── retry ─────────┘
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")] // JSON: "queued", "assigned", ...
pub enum JobStatus {
    /// Not claimable yet: an aggregation job whose chunks aren't all fulfilled.
    Waiting,
    /// Waiting for a worker to claim it.
    Queued,
    /// A worker claimed it but hasn't started proving yet.
    Assigned,
    /// A worker is generating the proof.
    Proving,
    /// Proof is done and stored. Final state.
    Fulfilled,
    /// Proving failed. Can be retried (goes back to `Queued`).
    Failed,
}

impl JobStatus {
    pub const ALL: [&'static str; 6] = [
        "waiting",
        "queued",
        "assigned",
        "proving",
        "fulfilled",
        "failed",
    ];

    /// The string stored in the database. Matches the JSON (serde) name.
    pub fn as_str(self) -> &'static str {
        match self {
            JobStatus::Waiting => "waiting",
            JobStatus::Queued => "queued",
            JobStatus::Assigned => "assigned",
            JobStatus::Proving => "proving",
            JobStatus::Fulfilled => "fulfilled",
            JobStatus::Failed => "failed",
        }
    }

    /// Returns true if the job will never change again.
    pub fn is_terminal(self) -> bool {
        matches!(self, JobStatus::Fulfilled)
    }

    /// Returns true if moving from `self` to `next` is allowed.
    pub fn can_transition_to(self, next: JobStatus) -> bool {
        use JobStatus::*;
        matches!(
            (self, next),
            (Waiting, Queued) // all chunks of its group fulfilled
                | (Waiting, Failed) // a chunk of its group failed for good
                | (Queued, Assigned)
                | (Assigned, Proving)
                | (Assigned, Queued) // worker lease expired before proving started
                | (Assigned, Failed) // e.g. download failed, out of retries
                | (Proving, Fulfilled)
                | (Proving, Failed)
                | (Proving, Queued) // worker lease expired during proving
                | (Failed, Queued) // retry
        )
    }
}

/// What a row in the job table stands for (design doc §6, job groups).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobKind {
    /// One request proven as one job.
    #[default]
    Single,
    /// A request split into chunks. Never proven directly; its proof is the
    /// aggregation job's proof.
    Group,
    /// One piece of a group, proven independently.
    Chunk,
    /// Verifies all chunk proofs of a group and checks that they link.
    Aggregate,
}

impl JobKind {
    pub const ALL: [&'static str; 4] = ["single", "group", "chunk", "aggregate"];

    pub fn as_str(self) -> &'static str {
        match self {
            JobKind::Single => "single",
            JobKind::Group => "group",
            JobKind::Chunk => "chunk",
            JobKind::Aggregate => "aggregate",
        }
    }
}

impl FromStr for JobKind {
    type Err = ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "single" => JobKind::Single,
            "group" => JobKind::Group,
            "chunk" => JobKind::Chunk,
            "aggregate" => JobKind::Aggregate,
            _ => {
                return Err(ParseEnumError {
                    kind: "job kind",
                    value: s.to_string(),
                    expected: &JobKind::ALL,
                });
            }
        })
    }
}

/// Enables `"queued".parse::<JobStatus>()`.
impl FromStr for JobStatus {
    type Err = ParseEnumError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Ok(match s {
            "waiting" => JobStatus::Waiting,
            "queued" => JobStatus::Queued,
            "assigned" => JobStatus::Assigned,
            "proving" => JobStatus::Proving,
            "fulfilled" => JobStatus::Fulfilled,
            "failed" => JobStatus::Failed,
            _ => {
                return Err(ParseEnumError {
                    kind: "job status",
                    value: s.to_string(),
                    expected: &JobStatus::ALL,
                });
            }
        })
    }
}

// Unit tests live next to the code. Run with `cargo test`.
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn as_str_matches_json_and_parses_back() {
        for name in JobStatus::ALL {
            let status: JobStatus = name.parse().unwrap();
            assert_eq!(status.as_str(), name);
            assert_eq!(
                serde_json::to_string(&status).unwrap(),
                format!("\"{name}\"")
            );
        }
        assert!("done".parse::<JobStatus>().is_err());
    }

    #[test]
    fn kind_as_str_matches_json_and_parses_back() {
        for name in JobKind::ALL {
            let kind: JobKind = name.parse().unwrap();
            assert_eq!(kind.as_str(), name);
            assert_eq!(serde_json::to_string(&kind).unwrap(), format!("\"{name}\""));
        }
    }

    #[test]
    fn happy_path_is_allowed() {
        assert!(JobStatus::Queued.can_transition_to(JobStatus::Assigned));
        assert!(JobStatus::Assigned.can_transition_to(JobStatus::Proving));
        assert!(JobStatus::Proving.can_transition_to(JobStatus::Fulfilled));
    }

    #[test]
    fn fulfilled_is_final() {
        assert!(JobStatus::Fulfilled.is_terminal());
        assert!(!JobStatus::Fulfilled.can_transition_to(JobStatus::Queued));
    }

    #[test]
    fn cannot_skip_states() {
        assert!(!JobStatus::Queued.can_transition_to(JobStatus::Fulfilled));
    }

    #[test]
    fn serializes_as_snake_case() {
        let json = serde_json::to_string(&JobStatus::Proving).unwrap();
        assert_eq!(json, "\"proving\"");
    }
}
