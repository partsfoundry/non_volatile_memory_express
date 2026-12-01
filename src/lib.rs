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
