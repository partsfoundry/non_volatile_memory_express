//! **Doorbell roles**: which of a queue's two doorbells [`crate::Capabilities::doorbell`] names.

/// A queue's role, which picks its doorbell: submission tails are even doorbells, completion
/// heads odd (sections 3.1.24 and 3.1.25).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Doorbell {
    /// The submission queue's tail doorbell: even index.
    SubmissionTail,
    /// The completion queue's head doorbell: odd index.
    CompletionHead,
}
