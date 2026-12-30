use serde::{Deserialize, Serialize};

/// Persistent download job state machine (spec section 8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum JobState {
    Pending,
    Resolving,
    AwaitingSelection,
    Queued,
    Downloading,
    Paused,
    Interrupted,
    Retrying,
    Verifying,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    pub const ALL: [JobState; 12] = [
        JobState::Pending,
        JobState::Resolving,
        JobState::AwaitingSelection,
        JobState::Queued,
        JobState::Downloading,
        JobState::Paused,
        JobState::Interrupted,
        JobState::Retrying,
        JobState::Verifying,
        JobState::Completed,
        JobState::Failed,
        JobState::Cancelled,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            JobState::Pending => "pending",
            JobState::Resolving => "resolving",
            JobState::AwaitingSelection => "awaiting_selection",
            JobState::Queued => "queued",
            JobState::Downloading => "downloading",
            JobState::Paused => "paused",
            JobState::Interrupted => "interrupted",
            JobState::Retrying => "retrying",
            JobState::Verifying => "verifying",
            JobState::Completed => "completed",
            JobState::Failed => "failed",
            JobState::Cancelled => "cancelled",
        }
    }

    pub fn parse(s: &str) -> Option<JobState> {
        JobState::ALL.iter().copied().find(|st| st.as_str() == s)
    }

    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            JobState::Completed | JobState::Failed | JobState::Cancelled
        )
    }

    /// States in which a transfer task is (or should be) running.
    pub fn is_active(&self) -> bool {
        matches!(
            self,
            JobState::Downloading | JobState::Retrying | JobState::Verifying
        )
    }

    pub fn can_transition_to(&self, next: JobState) -> bool {
        use JobState::*;
        if *self == next {
            return false;
        }
        match self {
            Pending => matches!(next, Resolving | Queued | Cancelled | Failed),
            Resolving => matches!(next, AwaitingSelection | Queued | Failed | Cancelled),
            AwaitingSelection => matches!(next, Queued | Cancelled),
            Queued => matches!(next, Downloading | Paused | Cancelled | Failed),
            Downloading => matches!(
                next,
                Paused | Interrupted | Retrying | Verifying | Failed | Cancelled | Queued
            ),
            Paused => matches!(next, Queued | Cancelled),
            Interrupted => matches!(next, Queued | Retrying | Cancelled | Failed),
            Retrying => matches!(
                next,
                Downloading | Paused | Interrupted | Failed | Cancelled | Queued
            ),
            Verifying => matches!(next, Completed | Failed | Cancelled | Interrupted),
            // Failed/Cancelled jobs can be retried by the user; Completed is final.
            Failed => matches!(next, Queued),
            Cancelled => matches!(next, Queued),
            Completed => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn string_round_trip() {
        for s in JobState::ALL {
            assert_eq!(JobState::parse(s.as_str()), Some(s));
        }
        assert_eq!(JobState::parse("nope"), None);
    }

    #[test]
    fn completed_is_final() {
        for s in JobState::ALL {
            assert!(!JobState::Completed.can_transition_to(s));
        }
    }

    #[test]
    fn no_self_transitions() {
        for s in JobState::ALL {
            assert!(!s.can_transition_to(s));
        }
    }

    #[test]
    fn happy_path_is_allowed() {
        use JobState::*;
        let path = [Pending, Queued, Downloading, Verifying, Completed];
        for w in path.windows(2) {
            assert!(w[0].can_transition_to(w[1]), "{:?}->{:?}", w[0], w[1]);
        }
    }

    #[test]
    fn pause_resume_and_retry_paths() {
        use JobState::*;
        assert!(Downloading.can_transition_to(Paused));
        assert!(Paused.can_transition_to(Queued));
        assert!(Failed.can_transition_to(Queued));
        assert!(!Paused.can_transition_to(Downloading));
        assert!(!Pending.can_transition_to(Completed));
    }
}
