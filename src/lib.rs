#![no_std]
#![forbid(unsafe_code)]
#![doc = include_str!("../README.md")]

mod capabilities;
mod command;
mod command_identifier_set;
mod completion;
mod configuration;
mod doorbell;
mod identifiers;
mod identify;
mod namespace;
mod page_size;
mod physical_region_page;
mod queues;
pub mod registers;

#[cfg(kani)]
mod verification;

pub use capabilities::Capabilities;
pub use command::{
    ADMIN_CREATE_IO_COMPLETION_QUEUE, ADMIN_CREATE_IO_SUBMISSION_QUEUE,
    ADMIN_DELETE_IO_COMPLETION_QUEUE, ADMIN_DELETE_IO_SUBMISSION_QUEUE, ADMIN_IDENTIFY,
    ADMIN_SET_FEATURES, CONTROLLER_OR_NAMESPACE_STRUCTURE_ACTIVE_NAMESPACE_LIST,
    CONTROLLER_OR_NAMESPACE_STRUCTURE_CONTROLLER, CONTROLLER_OR_NAMESPACE_STRUCTURE_NAMESPACE,
    Command, FEATURE_IDENTIFIER_NUMBER_OF_QUEUES, NON_VOLATILE_MEMORY_FLUSH,
    NON_VOLATILE_MEMORY_READ, NON_VOLATILE_MEMORY_WRITE,
};
pub use command_identifier_set::{CommandIdentifierSet, NotInFlightError};
pub use completion::{
    Completion, GENERIC_STATUS_INVALID_FIELD_IN_COMMAND, GENERIC_STATUS_SUCCESSFUL_COMPLETION,
    STATUS_CODE_TYPE_GENERIC,
};
pub use configuration::{
    admin_queue_attributes, controller_configuration_with_shutdown_notification,
    enabled_controller_configuration,
};
pub use doorbell::Doorbell;
pub use identifiers::{AdminQueueIdError, CommandId, IoQueueId};
pub use identify::{
    IdentifyController, IdentifyError, IdentifyNamespace, NamespaceError,
    parse_identify_controller, parse_identify_namespace,
};
pub use namespace::{Direction, Namespace, TransferCommandError};
pub use page_size::{PageSize, PageSizeError};
pub use physical_region_page::{
    PhysicalRegionPageError, PhysicalRegionPagePair, physical_region_page_list,
    physical_region_page_pair,
};
pub use queues::{CompletionQueue, ImpossibleHeadError, SubmissionQueue};
pub use registers::{
    CONTROLLER_STATUS_FATAL, CONTROLLER_STATUS_READY, CONTROLLER_STATUS_SHUTDOWN_COMPLETE,
    CONTROLLER_STATUS_SHUTDOWN_OCCURRING,
};

/// **The class code of every Non-Volatile Memory Express controller on Peripheral Component
/// Interconnect (PCI)**: base class 01h (mass storage), subclass 08h (non-volatile memory),
/// programming interface 02h (this specification's register interface), as the 24 bits of the
/// Class Code register.
///
/// A controller's vendor and device identifiers say who built it, and there are hundreds; the
/// class code is the one identity Non-Volatile Memory Express Base Specification 1.4, section 3.1
/// requires of all of them, so it is how a bus walk finds the controllers this crate drives.
#[doc(alias = "NVMe")]
pub const CLASS_CODE: u32 = 0x01_08_02;

#[cfg(test)]
mod tests {
    use super::CLASS_CODE;

    #[test]
    fn the_class_code_is_mass_storage_non_volatile_memory_express() {
        // Base class, subclass and programming interface, high byte first.
        assert_eq!(CLASS_CODE.to_be_bytes(), [0x00, 0x01, 0x08, 0x02]);
    }
}
