//! **Submission queue entries**: the opcodes, the Identify selectors and the builders that fill
//! the sixteen dwords of a command.

use memory_address_kinds::VirtualDeviceAddress;

use crate::physical_region_page::PhysicalRegionPagePair;
use crate::{CommandId, IoQueueId};

/// Create an I/O submission queue (admin opcode, section 5).
#[doc(alias = "Create I/O Submission Queue")]
pub const ADMIN_CREATE_IO_SUBMISSION_QUEUE: u8 = 0x01;
/// Create an I/O completion queue (admin opcode, section 5).
#[doc(alias = "Create I/O Completion Queue")]
pub const ADMIN_CREATE_IO_COMPLETION_QUEUE: u8 = 0x05;
/// Delete an I/O submission queue (admin opcode, section 5.6).
#[doc(alias = "Delete I/O Submission Queue")]
pub const ADMIN_DELETE_IO_SUBMISSION_QUEUE: u8 = 0x00;
/// Delete an I/O completion queue (admin opcode, section 5.5).
#[doc(alias = "Delete I/O Completion Queue")]
pub const ADMIN_DELETE_IO_COMPLETION_QUEUE: u8 = 0x04;
/// Fetch a controller or namespace data structure
/// ([`CONTROLLER_OR_NAMESPACE_STRUCTURE_CONTROLLER`],
/// [`CONTROLLER_OR_NAMESPACE_STRUCTURE_NAMESPACE`]).
pub const ADMIN_IDENTIFY: u8 = 0x06;
/// Set a feature of the controller, such as [`FEATURE_ID_NUMBER_OF_QUEUES`] (admin
/// opcode, section 5.21).
#[doc(alias = "Set Features")]
pub const ADMIN_SET_FEATURES: u8 = 0x09;

/// The Feature Identifier (`FID`) of Number of Queues (section 5.21.1.7): how many I/O submission
/// and completion queues the host asks the controller to allocate.
#[doc(alias = "FID")]
#[doc(alias = "Number of Queues")]
pub const FEATURE_ID_NUMBER_OF_QUEUES: u8 = 0x07;

/// Non-volatile memory (NVM) I/O command set opcodes (section 6). Flush is opcode 0, and it
/// is mandatory: section 6.8 requires every controller to implement it, so a caller can offer a
/// flush unconditionally.
#[doc(alias = "nvm")]
pub const NON_VOLATILE_MEMORY_FLUSH: u8 = 0x00;
/// Write logical blocks.
#[doc(alias = "nvm")]
pub const NON_VOLATILE_MEMORY_WRITE: u8 = 0x01;
/// Read logical blocks.
#[doc(alias = "nvm")]
pub const NON_VOLATILE_MEMORY_READ: u8 = 0x02;

/// The Identify selector (`CNS`, Controller or Namespace Structure) for a namespace's data
/// structure.
#[doc(alias = "CNS")]
pub const CONTROLLER_OR_NAMESPACE_STRUCTURE_NAMESPACE: u32 = 0x00;
/// The Identify selector (`CNS`, Controller or Namespace Structure) for the controller's own data
/// structure, rather than a namespace's.
#[doc(alias = "CNS")]
pub const CONTROLLER_OR_NAMESPACE_STRUCTURE_CONTROLLER: u32 = 0x01;
/// The Identify selector (`CNS`, Controller or Namespace Structure) for the active namespace list:
/// up to 1024 namespace identifiers, each 4 bytes little-endian, in increasing order, every one
/// greater than the namespace identifier the command carries (0 asks for the list from the
/// start), with the unused entries 0. [`crate::IdentifyController::maximum_namespace_id`] bounds
/// the identifiers it can hold.
#[doc(alias = "CNS")]
pub const CONTROLLER_OR_NAMESPACE_STRUCTURE_ACTIVE_NAMESPACE_LIST: u32 = 0x02;

/// One 64-byte submission queue entry, as sixteen dwords.
///
/// Each dword is a host value. The specification lays the entry out as little-endian dwords, so on
/// a little-endian host the `#[repr(C)]` array is the entry's bytes and a caller can copy it into
/// the ring as it is. On any host, [`Command::to_le_bytes`] gives the 64 bytes in wire order.
///
/// # Examples
///
/// ```
/// use memory_address_kinds::VirtualDeviceAddress;
/// use non_volatile_memory_express::{Command, CommandId, PhysicalRegionPagePair};
///
/// // Command identifier 3 reads four blocks from logical block 0x10 of namespace 1, into one page.
/// let [first_entry, second_entry] = [0x8000, 0].map(VirtualDeviceAddress::new);
/// let pages = PhysicalRegionPagePair { first_entry, second_entry };
/// let read = Command::read(CommandId::new(3), 1, 0x10, 4, pages);
/// let bytes = read.to_le_bytes();
/// assert_eq!(bytes[0], 0x02); // the Read opcode
/// assert_eq!(&bytes[2..4], &[3, 0]); // the command identifier
/// assert_eq!(&bytes[4..8], &[1, 0, 0, 0]); // the namespace
/// assert_eq!(&bytes[24..28], &[0x00, 0x80, 0, 0]); // the first page entry
/// assert_eq!(&bytes[40..44], &[0x10, 0, 0, 0]); // the starting logical block
/// assert_eq!(&bytes[48..50], &[3, 0]); // four blocks, 0-based on the wire
/// ```
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Command([u32; 16]);

impl Command {
    /// The common prefix every builder shares: opcode and command identifier in dword 0 (no fused
    /// operation, PRP data transfers), namespace id in dword 1, PRP1 and PRP2 in dwords 6 to 9.
    fn new(
        opcode: u8,
        command_id: CommandId,
        namespace_id: u32,
        first_entry: VirtualDeviceAddress,
        next_entry: VirtualDeviceAddress,
    ) -> Self {
        let mut dwords = [0u32; 16];
        dwords[0] = opcode as u32 | (command_id.get() as u32) << 16;
        dwords[1] = namespace_id;
        // The PRP entries are packed as bare device words.
        let first_entry = first_entry.get();
        let next_entry = next_entry.get();
        dwords[6] = first_entry as u32;
        dwords[7] = (first_entry >> 32) as u32;
        dwords[8] = next_entry as u32;
        dwords[9] = (next_entry >> 32) as u32;
        Command(dwords)
    }

    /// Identify (admin): the 4096-byte data structure named by `controller_or_namespace_structure`
    /// lands at `data_physical_address`.
    ///
    /// # Examples
    ///
    /// ```
    /// use memory_address_kinds::VirtualDeviceAddress;
    /// use non_volatile_memory_express::{
    ///     ADMIN_IDENTIFY, CONTROLLER_OR_NAMESPACE_STRUCTURE_NAMESPACE, Command, CommandId,
    /// };
    ///
    /// // Command identifier 2 asks for namespace 1's data structure, written to device address 0x9000.
    /// let command_id = CommandId::new(2);
    /// let data = VirtualDeviceAddress::new(0x9000);
    /// let identify =
    ///     Command::identify(command_id, CONTROLLER_OR_NAMESPACE_STRUCTURE_NAMESPACE, 1, data);
    /// let bytes = identify.to_le_bytes();
    /// assert_eq!(bytes[0], ADMIN_IDENTIFY);
    /// assert_eq!(&bytes[4..8], &[1, 0, 0, 0]); // the namespace
    /// assert_eq!(&bytes[24..28], &[0x00, 0x90, 0, 0]); // where the answer lands
    /// assert_eq!(&bytes[40..44], &[0, 0, 0, 0]); // the selector: a namespace
    /// ```
    #[must_use]
    pub fn identify(
        command_id: CommandId,
        controller_or_namespace_structure: u32,
        namespace_id: u32,
        data_physical_address: VirtualDeviceAddress,
    ) -> Self {
        let mut command = Self::new(
            ADMIN_IDENTIFY,
            command_id,
            namespace_id,
            data_physical_address,
            VirtualDeviceAddress::new(0),
        );
        command.0[10] = controller_or_namespace_structure;
        command
    }

    /// Create I/O Completion Queue (admin): queue `queue_id`, `entries` deep, physically contiguous
    /// (`PC`=1) at `queue_physical_address`. Interrupts stay off (`IEN`=0): the driver completes by
    /// polling the phase tag, so no vector is named and none is needed.
    ///
    /// The caller keeps `entries` within [`crate::Capabilities::maximum_queue_entries`]; this
    /// builder does not check it.
    ///
    /// # Panics
    ///
    /// On `entries` below 2, the specification's minimum queue size.
    ///
    /// # Examples
    ///
    /// ```
    /// use memory_address_kinds::VirtualDeviceAddress;
    /// use non_volatile_memory_express::{
    ///     ADMIN_CREATE_IO_COMPLETION_QUEUE, AdminQueueIdError, Command, CommandId, IoQueueId,
    /// };
    ///
    /// // Command identifier 4 creates completion queue 1, 64 entries deep, at device address 0x20000.
    /// let queue_id = IoQueueId::new(1)?;
    /// let ring = VirtualDeviceAddress::new(0x2_0000);
    /// let create = Command::create_io_completion_queue(CommandId::new(4), queue_id, 64, ring);
    /// let bytes = create.to_le_bytes();
    /// assert_eq!(bytes[0], ADMIN_CREATE_IO_COMPLETION_QUEUE);
    /// assert_eq!(&bytes[40..44], &[1, 0, 63, 0]); // the queue, and its 0-based depth
    /// assert_eq!(&bytes[44..48], &[1, 0, 0, 0]); // physically contiguous, interrupts off
    /// # Ok::<(), AdminQueueIdError>(())
    /// ```
    #[must_use]
    pub fn create_io_completion_queue(
        command_id: CommandId,
        queue_id: IoQueueId,
        entries: u16,
        queue_physical_address: VirtualDeviceAddress,
    ) -> Self {
        let mut command = Self::new(
            ADMIN_CREATE_IO_COMPLETION_QUEUE,
            command_id,
            0,
            queue_physical_address,
            VirtualDeviceAddress::new(0),
        );
        assert!(entries >= 2, "an I/O queue holds at least two entries");
        command.0[10] = u32::from(queue_id.get()) | ((entries as u32 - 1) << 16);
        command.0[11] = 1; // PC only; IEN=0
        command
    }

    /// Create I/O Submission Queue (admin): queue `queue_id`, `entries` deep, physically contiguous at
    /// `queue_physical_address`, completing into completion queue `completion_queue_id` (which must already exist,
    /// so the pair is created completion queue first).
    ///
    /// The caller keeps `entries` within [`crate::Capabilities::maximum_queue_entries`]; this
    /// builder does not check it.
    ///
    /// # Panics
    ///
    /// On `entries` below 2, the specification's minimum queue size.
    ///
    /// # Examples
    ///
    /// ```
    /// use memory_address_kinds::VirtualDeviceAddress;
    /// use non_volatile_memory_express::{
    ///     ADMIN_CREATE_IO_SUBMISSION_QUEUE, AdminQueueIdError, Command, CommandId, IoQueueId,
    /// };
    ///
    /// // Command identifier 5 creates submission queue 1, 64 entries deep, at device address 0x30000,
    /// // completing into completion queue 1.
    /// let queue_id = IoQueueId::new(1)?;
    /// let ring = VirtualDeviceAddress::new(0x3_0000);
    /// let create =
    ///     Command::create_io_submission_queue(CommandId::new(5), queue_id, 64, queue_id, ring);
    /// let bytes = create.to_le_bytes();
    /// assert_eq!(bytes[0], ADMIN_CREATE_IO_SUBMISSION_QUEUE);
    /// assert_eq!(&bytes[40..44], &[1, 0, 63, 0]); // the queue, and its 0-based depth
    /// assert_eq!(&bytes[44..48], &[1, 0, 1, 0]); // physically contiguous, completion queue 1
    /// # Ok::<(), AdminQueueIdError>(())
    /// ```
    #[must_use]
    pub fn create_io_submission_queue(
        command_id: CommandId,
        queue_id: IoQueueId,
        entries: u16,
        completion_queue_id: IoQueueId,
        queue_physical_address: VirtualDeviceAddress,
    ) -> Self {
        let mut command = Self::new(
            ADMIN_CREATE_IO_SUBMISSION_QUEUE,
            command_id,
            0,
            queue_physical_address,
            VirtualDeviceAddress::new(0),
        );
        assert!(entries >= 2, "an I/O queue holds at least two entries");
        command.0[10] = u32::from(queue_id.get()) | ((entries as u32 - 1) << 16);
        command.0[11] = 1 | u32::from(completion_queue_id.get()) << 16; // physically contiguous, and the paired completion queue
        command
    }

    /// Delete I/O Submission Queue (admin): queue `queue_id`. When it completes successfully,
    /// every command submitted to that queue has completed, and the controller posts nothing more
    /// for any of them; a command that had no completion posted is aborted (section 5.6). Its
    /// ring memory is then the host's again.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{
    ///     ADMIN_DELETE_IO_SUBMISSION_QUEUE, AdminQueueIdError, Command, CommandId, IoQueueId,
    /// };
    ///
    /// let delete = Command::delete_io_submission_queue(CommandId::new(6), IoQueueId::new(1)?);
    /// let bytes = delete.to_le_bytes();
    /// assert_eq!(bytes[0], ADMIN_DELETE_IO_SUBMISSION_QUEUE);
    /// assert_eq!(&bytes[40..42], &[1, 0]); // the queue
    /// # Ok::<(), AdminQueueIdError>(())
    /// ```
    #[must_use]
    pub fn delete_io_submission_queue(command_id: CommandId, queue_id: IoQueueId) -> Self {
        let mut command = Self::new(
            ADMIN_DELETE_IO_SUBMISSION_QUEUE,
            command_id,
            0,
            VirtualDeviceAddress::new(0),
            VirtualDeviceAddress::new(0),
        );
        command.0[10] = u32::from(queue_id.get());
        command
    }

    /// Delete I/O Completion Queue (admin): queue `queue_id`. Every submission queue paired with
    /// it must be deleted first, or the command fails with Invalid Queue Deletion (section 5.5).
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{
    ///     ADMIN_DELETE_IO_COMPLETION_QUEUE, AdminQueueIdError, Command, CommandId, IoQueueId,
    /// };
    ///
    /// // Delete the submission queue first, then the completion queue it was paired with.
    /// let delete = Command::delete_io_completion_queue(CommandId::new(7), IoQueueId::new(1)?);
    /// let bytes = delete.to_le_bytes();
    /// assert_eq!(bytes[0], ADMIN_DELETE_IO_COMPLETION_QUEUE);
    /// assert_eq!(&bytes[40..42], &[1, 0]); // the queue
    /// # Ok::<(), AdminQueueIdError>(())
    /// ```
    #[must_use]
    pub fn delete_io_completion_queue(command_id: CommandId, queue_id: IoQueueId) -> Self {
        let mut command = Self::new(
            ADMIN_DELETE_IO_COMPLETION_QUEUE,
            command_id,
            0,
            VirtualDeviceAddress::new(0),
            VirtualDeviceAddress::new(0),
        );
        command.0[10] = u32::from(queue_id.get());
        command
    }

    /// Read (the NVM command set's I/O read): `blocks` logical blocks starting at `starting_logical_block`, into the
    /// pages `pages` names. `blocks` is the real count; the wire field is 0-based and this builder
    /// does the subtraction, so a caller cannot get the off-by-one wrong.
    ///
    /// The [`Command`] documentation has an example.
    ///
    /// # Panics
    ///
    /// On `blocks` of 0, which the 0-based wire field cannot carry: it would wrap to 65536.
    #[must_use]
    pub fn read(
        command_id: CommandId,
        namespace_id: u32,
        starting_logical_block: u64,
        blocks: u16,
        pages: PhysicalRegionPagePair,
    ) -> Self {
        Self::transfer(
            NON_VOLATILE_MEMORY_READ,
            command_id,
            namespace_id,
            starting_logical_block,
            blocks,
            pages,
        )
    }

    /// FLUSH (I/O): make everything the controller has already acknowledged for `namespace_id` durable
    /// (section 6.8). No data transfer, so no PRPs and no LBA range; the command completes when
    /// the volatile write cache, if the controller has one, has been committed.
    ///
    /// **Mandatory for every controller**, so a caller can offer a flush without negotiating
    /// anything. A controller with no volatile write cache completes it as a no-op, and that is a
    /// truthful yes rather than a silent one: the data really is durable.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{Command, CommandId, NON_VOLATILE_MEMORY_FLUSH};
    ///
    /// let flush = Command::flush(CommandId::new(8), 1);
    /// let bytes = flush.to_le_bytes();
    /// assert_eq!(bytes[0], NON_VOLATILE_MEMORY_FLUSH);
    /// assert_eq!(&bytes[2..4], &[8, 0]); // the command identifier
    /// assert_eq!(&bytes[4..8], &[1, 0, 0, 0]); // the namespace
    /// assert!(bytes[8..].iter().all(|&byte| byte == 0)); // no data, no range
    /// ```
    #[must_use]
    pub fn flush(command_id: CommandId, namespace_id: u32) -> Self {
        Self::new(
            NON_VOLATILE_MEMORY_FLUSH,
            command_id,
            namespace_id,
            VirtualDeviceAddress::new(0),
            VirtualDeviceAddress::new(0),
        )
    }

    /// WRITE (I/O): the same addressing as [`Command::read`], the other direction.
    ///
    /// # Examples
    ///
    /// ```
    /// use memory_address_kinds::VirtualDeviceAddress;
    /// use non_volatile_memory_express::{
    ///     Command, CommandId, NON_VOLATILE_MEMORY_WRITE, PhysicalRegionPagePair,
    /// };
    ///
    /// // Command identifier 9 writes one block to logical block 0 of namespace 1, from one page.
    /// let [first_entry, second_entry] = [0xa000, 0].map(VirtualDeviceAddress::new);
    /// let pages = PhysicalRegionPagePair { first_entry, second_entry };
    /// let write = Command::write(CommandId::new(9), 1, 0, 1, pages);
    /// let bytes = write.to_le_bytes();
    /// assert_eq!(bytes[0], NON_VOLATILE_MEMORY_WRITE);
    /// assert_eq!(&bytes[48..50], &[0, 0]); // one block, 0-based on the wire
    /// ```
    ///
    /// # Panics
    ///
    /// On `blocks` of 0, which the 0-based wire field cannot carry: it would wrap to 65536.
    #[must_use]
    pub fn write(
        command_id: CommandId,
        namespace_id: u32,
        starting_logical_block: u64,
        blocks: u16,
        pages: PhysicalRegionPagePair,
    ) -> Self {
        Self::transfer(
            NON_VOLATILE_MEMORY_WRITE,
            command_id,
            namespace_id,
            starting_logical_block,
            blocks,
            pages,
        )
    }

    /// Set Features, Number of Queues (admin, section 5.21.1.7): ask the controller for
    /// `submission_queues` I/O submission queues and `completion_queues` I/O completion queues,
    /// not counting the admin pair. A host sends it once after it enables the controller and before
    /// it creates any I/O queue. `submission_queues` and `completion_queues` are the real counts;
    /// the wire fields are 0-based and this builder does the subtraction.
    ///
    /// The controller may allocate a different number. Dword 0 of the completion,
    /// [`crate::Completion::result`], carries the counts it allocated, also 0-based: submission
    /// queues in bits 0:15 and completion queues in bits 16:31. The caller creates no more queues
    /// than that.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{
    ///     ADMIN_SET_FEATURES, Command, CommandId, FEATURE_ID_NUMBER_OF_QUEUES,
    /// };
    ///
    /// // Command identifier 1 asks for one I/O submission queue and one I/O completion queue.
    /// let set = Command::set_number_of_queues(CommandId::new(1), 1, 1);
    /// let bytes = set.to_le_bytes();
    /// assert_eq!(bytes[0], ADMIN_SET_FEATURES);
    /// assert_eq!(bytes[40], FEATURE_ID_NUMBER_OF_QUEUES);
    /// assert_eq!(&bytes[44..48], &[0, 0, 0, 0]); // one of each, 0-based on the wire
    /// ```
    ///
    /// # Panics
    ///
    /// On either count of 0: a host that sends this command asks for at least one queue of each
    /// kind, and the 0-based wire field cannot carry 0.
    #[doc(alias = "Set Features")]
    #[doc(alias = "Number of Queues")]
    #[must_use]
    pub fn set_number_of_queues(
        command_id: CommandId,
        submission_queues: u16,
        completion_queues: u16,
    ) -> Self {
        assert!(
            submission_queues != 0 && completion_queues != 0,
            "a host asks for at least one queue of each kind"
        );
        let mut command = Self::new(
            ADMIN_SET_FEATURES,
            command_id,
            0,
            VirtualDeviceAddress::new(0),
            VirtualDeviceAddress::new(0),
        );
        command.0[10] = u32::from(FEATURE_ID_NUMBER_OF_QUEUES);
        command.0[11] = u32::from(submission_queues - 1) | u32::from(completion_queues - 1) << 16;
        command
    }

    /// The sixteen dwords of the entry, each a host value, dword 0 first. A caller on a
    /// little-endian host may copy them into the ring as they are; [`Command::to_le_bytes`] gives
    /// the wire order on any host.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{Command, CommandId};
    ///
    /// let flush = Command::flush(CommandId::new(8), 1);
    /// assert_eq!(flush.as_dwords()[0], 8 << 16); // the Flush opcode is 0
    /// assert_eq!(flush.as_dwords()[1], 1); // the namespace
    /// ```
    #[must_use]
    pub fn as_dwords(&self) -> &[u32; 16] {
        &self.0
    }

    /// The 64 bytes of the entry in the order the controller reads them: each dword
    /// little-endian, dword 0 first. A caller on any host writes these to the ring.
    #[must_use]
    pub fn to_le_bytes(&self) -> [u8; 64] {
        let mut bytes = [0u8; 64];
        for (chunk, double_word) in bytes.chunks_exact_mut(4).zip(self.0) {
            chunk.copy_from_slice(&double_word.to_le_bytes());
        }
        bytes
    }

    /// The body `read` and `write` share, which differ only in their opcode.
    fn transfer(
        opcode: u8,
        command_id: CommandId,
        namespace_id: u32,
        starting_logical_block: u64,
        blocks: u16,
        pages: PhysicalRegionPagePair,
    ) -> Self {
        assert!(blocks != 0, "a zero-block transfer has no wire encoding");
        let mut command = Self::new(
            opcode,
            command_id,
            namespace_id,
            pages.first_entry,
            pages.second_entry,
        );
        command.0[10] = starting_logical_block as u32;
        command.0[11] = (starting_logical_block >> 32) as u32;
        command.0[12] = (blocks - 1) as u32;
        command
    }
}

/// The queue dwords' fields share no bit by construction: a `u16` in the low half and a `u16`
/// shifted to the high half, which the compiler checks here; the mutation exclusions for
/// [`Command::create_io_completion_queue`] and [`Command::create_io_submission_queue`] name this
/// constant. The constant-assertion lint is off on purpose: the assertion is constant by
/// construction, and the compiler checking it is its job.
#[allow(clippy::assertions_on_constants, clippy::eq_op, dead_code)]
const QUEUE_DOUBLE_WORD_FIELDS_DO_NOT_OVERLAP: () = assert!(0xffffu32 + (0xffff << 16) == u32::MAX);

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: u16) -> CommandId {
        CommandId::new(value)
    }

    fn queue(value: u16) -> IoQueueId {
        IoQueueId::new(value).expect("a test names an I/O queue")
    }

    fn pages(first_entry: u64, next_entry: u64) -> PhysicalRegionPagePair {
        PhysicalRegionPagePair {
            first_entry: VirtualDeviceAddress::new(first_entry),
            second_entry: VirtualDeviceAddress::new(next_entry),
        }
    }

    #[test]
    fn a_read_command_encodes_the_specified_dwords() {
        let command = Command::read(id(7), 1, 0x1_0000_0008, 8, pages(0xdead_b000, 0));
        assert_eq!(
            command.0[0],
            0x02 | 7 << 16,
            "opcode and command id share dword 0"
        );
        assert_eq!(command.0[1], 1, "namespace id");
        assert_eq!(
            (command.0[6], command.0[7]),
            (0xdead_b000, 0),
            "PRP1 split across 6/7"
        );
        assert_eq!(
            (command.0[10], command.0[11]),
            (8, 1),
            "starting logical block address split across 10/11"
        );
        assert_eq!(command.0[12], 7, "the block count is 0-based on the wire");
    }

    #[test]
    fn a_write_command_encodes_the_specified_dwords() {
        // The mirror of the read test: `write` differs from `read` only in its opcode.
        let command = Command::write(id(7), 1, 0x1_0000_0008, 8, pages(0xdead_b000, 0));
        assert_eq!(
            command.0[0],
            0x01 | 7 << 16,
            "opcode and command id share dword 0"
        );
        assert_eq!(command.0[1], 1, "namespace id");
        assert_eq!(
            (command.0[6], command.0[7]),
            (0xdead_b000, 0),
            "PRP1 split across 6/7"
        );
        assert_eq!(
            (command.0[10], command.0[11]),
            (8, 1),
            "starting logical block address split across 10/11"
        );
        assert_eq!(command.0[12], 7, "the block count is 0-based on the wire");
    }

    #[test]
    fn the_next_entry_lands_in_dwords_eight_and_nine() {
        let command = Command::read(id(1), 1, 0, 1, pages(0x1000, 0x2_0000_3000));
        assert_eq!(
            (command.0[8], command.0[9]),
            (0x3000, 2),
            "PRP2 split across 8/9"
        );
    }

    #[test]
    fn a_flush_command_carries_only_the_opcode_identifier_and_namespace() {
        let command = Command::flush(id(9), 4);
        let mut expected = [0u32; 16];
        expected[0] = NON_VOLATILE_MEMORY_FLUSH as u32 | 9 << 16;
        expected[1] = 4;
        assert_eq!(command.0, expected);
    }

    #[test]
    fn an_identify_command_names_its_structure_in_double_word_ten() {
        let command = Command::identify(
            id(3),
            CONTROLLER_OR_NAMESPACE_STRUCTURE_CONTROLLER,
            0,
            VirtualDeviceAddress::new(0x8000),
        );
        assert_eq!(command.0[0], ADMIN_IDENTIFY as u32 | 3 << 16);
        assert_eq!(command.0[6], 0x8000);
        assert_eq!(command.0[10], 1);
    }

    #[test]
    fn queue_creation_packs_size_and_pairing() {
        let completion_queue_command = Command::create_io_completion_queue(
            id(1),
            queue(3),
            16,
            VirtualDeviceAddress::new(0x2000),
        );
        assert_eq!(
            completion_queue_command.0[0] & 0xff,
            ADMIN_CREATE_IO_COMPLETION_QUEUE as u32
        );
        assert_eq!(
            completion_queue_command.0[10],
            3 | 15 << 16,
            "queue id, and the 0-based size"
        );
        assert_eq!(
            completion_queue_command.0[11], 1,
            "physically contiguous, interrupts off"
        );
        let submission_queue_command = Command::create_io_submission_queue(
            id(2),
            queue(3),
            16,
            queue(3),
            VirtualDeviceAddress::new(0x3000),
        );
        assert_eq!(
            submission_queue_command.0[0] & 0xff,
            ADMIN_CREATE_IO_SUBMISSION_QUEUE as u32
        );
        assert_eq!(submission_queue_command.0[10], 3 | 15 << 16);
        assert_eq!(
            submission_queue_command.0[11],
            1 | 3 << 16,
            "physically contiguous, and the paired completion queue id"
        );
    }

    #[test]
    fn queue_deletion_names_only_the_queue() {
        let mut expected = [0u32; 16];
        expected[0] = ADMIN_DELETE_IO_SUBMISSION_QUEUE as u32 | 7 << 16;
        expected[10] = 0xfffe;
        assert_eq!(
            Command::delete_io_submission_queue(id(7), queue(0xfffe)).0,
            expected
        );
        expected[0] = ADMIN_DELETE_IO_COMPLETION_QUEUE as u32 | 8 << 16;
        assert_eq!(
            Command::delete_io_completion_queue(id(8), queue(0xfffe)).0,
            expected
        );
    }

    /// Two entries is the smallest queue the specification allows, and the builders accept it:
    /// the 0-based size field then reads 1.
    #[test]
    fn queue_creation_accepts_the_two_entry_minimum() {
        assert_eq!(
            Command::create_io_completion_queue(
                id(1),
                queue(1),
                2,
                VirtualDeviceAddress::new(0x2000)
            )
            .0[10],
            1 | 1 << 16
        );
        assert_eq!(
            Command::create_io_submission_queue(
                id(1),
                queue(1),
                2,
                queue(1),
                VirtualDeviceAddress::new(0x3000)
            )
            .0[10],
            1 | 1 << 16
        );
    }

    #[test]
    #[should_panic(expected = "an I/O queue holds at least two entries")]
    fn a_one_entry_completion_queue_is_refused() {
        let _ = Command::create_io_completion_queue(
            id(1),
            queue(1),
            1,
            VirtualDeviceAddress::new(0x2000),
        );
    }

    #[test]
    #[should_panic(expected = "an I/O queue holds at least two entries")]
    fn a_zero_entry_submission_queue_is_refused_rather_than_overflowing() {
        let _ = Command::create_io_submission_queue(
            id(1),
            queue(1),
            0,
            queue(1),
            VirtualDeviceAddress::new(0x3000),
        );
    }

    #[test]
    fn set_number_of_queues_names_the_feature_and_packs_both_counts_0_based() {
        let mut expected = [0u32; 16];
        expected[0] = ADMIN_SET_FEATURES as u32 | 3 << 16;
        expected[10] = 0x07;
        expected[11] = 4 | 6 << 16;
        assert_eq!(Command::set_number_of_queues(id(3), 5, 7).0, expected);
        // The widest counts: 65,535 queues of each kind, 0xfffe on the wire.
        assert_eq!(
            Command::set_number_of_queues(id(3), u16::MAX, u16::MAX).0[11],
            0xfffe | 0xfffe << 16
        );
        assert_eq!(Command::set_number_of_queues(id(3), 1, 1).0[11], 0);
    }

    #[test]
    #[should_panic(expected = "a host asks for at least one queue of each kind")]
    fn set_number_of_queues_refuses_zero_submission_queues() {
        let _ = Command::set_number_of_queues(id(1), 0, 1);
    }

    #[test]
    #[should_panic(expected = "a host asks for at least one queue of each kind")]
    fn set_number_of_queues_refuses_zero_completion_queues() {
        let _ = Command::set_number_of_queues(id(1), 1, 0);
    }

    #[test]
    fn the_byte_form_puts_each_double_word_little_endian_in_order() {
        let mut dwords = [0u32; 16];
        for (index, double_word) in dwords.iter_mut().enumerate() {
            *double_word = 0x0403_0201 + 0x1010_1010 * index as u32;
        }
        let bytes = Command(dwords).to_le_bytes();
        for (index, chunk) in bytes.chunks_exact(4).enumerate() {
            let low = 1 + 0x10 * index as u8;
            assert_eq!(chunk, [low, low + 1, low + 2, low + 3], "dword {index}");
        }
    }

    #[test]
    fn queue_creation_words_pack_disjoint_halves_so_or_and_xor_agree() {
        // Three `| -> ^` mutants survive in `create_io_completion_queue` and
        // `create_io_submission_queue`, all the same shape: a `u16`-width field on the right of
        // `|`, shifted left by 16, next to a value that only ever occupies the low 16 bits. A left
        // shift by 16 zeroes the low 16 bits of *anything*, so the two halves can never share a
        // bit, checked here at the widest a `u16` can be.
        assert_eq!(
            0xffffu32 & (0xffffu32 << 16),
            0,
            "queue id and 1 against the shifted half"
        );
    }
}
