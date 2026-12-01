//! **Identifier types**: the command identifier and the I/O queue identifier, each its own type,
//! so a builder never takes one where the other, a depth or a count belongs.

/// **A command identifier** (`CID`): the 16-bit value a driver puts in dword 0 of a submission
/// entry and the controller echoes back in its completion, so the two can be matched.
/// [`crate::CommandIdentifierSet::acquire`] hands one out, and
/// [`crate::CommandIdentifierSet::release`] takes it back. Every 16-bit value is a valid
/// identifier.
///
/// # Examples
///
/// ```
/// use non_volatile_memory_express::CommandId;
///
/// let command_id = CommandId::new(7);
/// assert_eq!(command_id.get(), 7);
/// ```
#[doc(alias = "CID")]
#[doc(alias = "command identifier")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CommandId(u16);

impl CommandId {
    /// The command identifier `value`.
    #[must_use]
    pub const fn new(value: u16) -> Self {
        CommandId(value)
    }

    /// The identifier as the 16-bit value the wire carries.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// **An I/O queue identifier** (`QID`): the number of an I/O submission or completion queue,
/// from 1 to 65,535. Queue identifier 0 names the admin pair, which the controller sets up from
/// its registers rather than from a command, so the queue builders that take this type cannot be
/// handed it. A doorbell is reached by the raw number instead, through
/// [`crate::Capabilities::doorbell`], since the admin pair has doorbells too.
///
/// # Examples
///
/// ```
/// use non_volatile_memory_express::{AdminQueueIdError, IoQueueId};
///
/// let queue_id = IoQueueId::new(1)?;
/// assert_eq!(queue_id.get(), 1);
/// assert_eq!(IoQueueId::new(0), Err(AdminQueueIdError::new()));
/// # Ok::<(), AdminQueueIdError>(())
/// ```
#[doc(alias = "QID")]
#[doc(alias = "queue identifier")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct IoQueueId(u16);

impl IoQueueId {
    /// The I/O queue identifier `value`.
    ///
    /// # Errors
    ///
    /// [`AdminQueueIdError`] when `value` is 0, the admin pair's identifier.
    pub const fn new(value: u16) -> Result<Self, AdminQueueIdError> {
        if value == 0 {
            return Err(AdminQueueIdError::new());
        }
        Ok(IoQueueId(value))
    }

    /// The identifier as the 16-bit value the wire carries, never 0.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// **Queue identifier 0 offered as an I/O queue**, refused by [`IoQueueId::new`]: 0 names the
/// admin pair, which no queue command creates or deletes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct AdminQueueIdError {}

impl AdminQueueIdError {
    /// The error [`IoQueueId::new`] returns for 0, for a caller that compares against it.
    #[must_use]
    pub const fn new() -> Self {
        AdminQueueIdError {}
    }
}

impl Default for AdminQueueIdError {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Display for AdminQueueIdError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str("queue identifier 0 names the admin pair, not an I/O queue")
    }
}

impl core::error::Error for AdminQueueIdError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_io_queue_identifier_refuses_only_the_admin_pair() {
        assert_eq!(IoQueueId::new(0), Err(AdminQueueIdError::new()));
        assert_eq!(IoQueueId::new(1).map(IoQueueId::get), Ok(1));
        assert_eq!(IoQueueId::new(u16::MAX).map(IoQueueId::get), Ok(u16::MAX));
    }

    #[test]
    fn a_command_identifier_keeps_its_value() {
        assert_eq!(CommandId::new(0).get(), 0);
        assert_eq!(CommandId::new(u16::MAX).get(), u16::MAX);
    }

    #[test]
    fn the_admin_queue_refusal_prints_what_it_refused() {
        extern crate std;
        use std::string::ToString;
        assert_eq!(
            AdminQueueIdError::default().to_string(),
            "queue identifier 0 names the admin pair, not an I/O queue"
        );
    }
}
