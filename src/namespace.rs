//! **The bounds check and transfer builder** for one namespace.

use memory_address_kinds::VirtualDeviceAddress;

use crate::command::Command;
use crate::identify::{IdentifyNamespace, NamespaceError};
use crate::physical_region_page::{PhysicalRegionPageError, physical_region_page_pair};
use crate::{CommandId, PageSize};

/// **Which way a transfer moves data**: from the device into host memory, or from host memory to
/// the device. [`Namespace::transfer_command`] takes one so that a call site says which command it
/// builds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Direction {
    /// Device to host: the NVM Read command ([`Command::read`]).
    Read,
    /// Host to device: the NVM Write command ([`Command::write`]).
    Write,
}

/// **What a transfer needs to know about the namespace it addresses**: its capacity, the size of
/// the transfer unit the driver moves, how many logical blocks one unit covers, and the memory page
/// size the controller was enabled with. A driver builds it once from the Identify answer
/// ([`Namespace::from_identify`]) and asks it whether a block exists and for the command that moves
/// one. The four facts are fixed together at construction, so no call can pass a unit that
/// disagrees with the block count the commands use, or a page size the controller was not given.
///
/// # Examples
///
/// ```
/// use memory_address_kinds::VirtualDeviceAddress;
/// use non_volatile_memory_express::{
///     CommandId, Direction, NON_VOLATILE_MEMORY_READ, Namespace, PageSize, TransferCommandError,
/// };
///
/// // An 8 MiB namespace of 512-byte logical blocks holds 2048 blocks of 4096 bytes, numbered 0 to
/// // 2047, and each one is 8 logical blocks. The controller was enabled with 4 KiB pages.
/// let page_size = PageSize::new(4096)?;
/// let namespace = Namespace::new(8 << 20, 4096, 8, page_size)?;
/// assert!(namespace.holds_whole_block(2047));
/// assert!(!namespace.holds_whole_block(2048));
///
/// let command_id = CommandId::new(7);
/// let buffer = VirtualDeviceAddress::new(0x4001_5000);
/// let command = namespace.transfer_command(command_id, 1, 2047, buffer, Direction::Read)?;
/// assert_eq!(command.as_dwords()[0] & 0xff, u32::from(NON_VOLATILE_MEMORY_READ));
/// assert!(matches!(
///     namespace.transfer_command(command_id, 1, 2048, buffer, Direction::Read),
///     Err(TransferCommandError::BlockOutsideNamespace { block: 2048, .. })
/// ));
/// # Ok::<(), Box<dyn core::error::Error>>(())
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct Namespace {
    capacity_bytes: u64,
    unit_size_bytes: u64,
    blocks_per_transfer: u16,
    memory_page: PageSize,
}

impl Namespace {
    /// A namespace of `capacity_bytes`, served in transfer units of `unit_size_bytes`, each covering
    /// `blocks_per_transfer` logical blocks, on a controller enabled with `page_size`, for a
    /// caller that has no Identify parse to hand.
    ///
    /// # Errors
    ///
    /// - [`NamespaceError::ZeroUnitBytes`] when `unit_size_bytes` is 0.
    /// - [`NamespaceError::ZeroBlocksPerTransfer`] when `blocks_per_transfer` is 0.
    /// - [`NamespaceError::UnitNotDivisible`] when `unit_size_bytes` is not a whole multiple of
    ///   `blocks_per_transfer`, since such a unit names no logical block size.
    pub fn new(
        capacity_bytes: u64,
        unit_size_bytes: u64,
        blocks_per_transfer: u16,
        page_size: PageSize,
    ) -> Result<Self, NamespaceError> {
        if unit_size_bytes == 0 {
            return Err(NamespaceError::ZeroUnitBytes);
        }
        if blocks_per_transfer == 0 {
            return Err(NamespaceError::ZeroBlocksPerTransfer);
        }
        if unit_size_bytes % u64::from(blocks_per_transfer) != 0 {
            return Err(NamespaceError::UnitNotDivisible {
                unit_size_bytes,
                blocks_per_transfer,
            });
        }
        Ok(Namespace {
            capacity_bytes,
            unit_size_bytes,
            blocks_per_transfer,
            memory_page: page_size,
        })
    }

    /// The namespace Identify describes, served in transfer units of `unit_size_bytes` on a controller
    /// enabled with `page_size`.
    ///
    /// # Errors
    ///
    /// - Every error of [`IdentifyNamespace::blocks_per_transfer`], for a unit the namespace
    ///   cannot serve.
    /// - [`NamespaceError::CapacityOverflow`] for a capacity too large for a `u64` byte count.
    pub fn from_identify(
        identify: &IdentifyNamespace,
        unit_size_bytes: u64,
        page_size: PageSize,
    ) -> Result<Self, NamespaceError> {
        let blocks_per_transfer = identify.blocks_per_transfer(unit_size_bytes)?;
        let capacity_bytes = identify
            .size_in_logical_blocks
            .checked_mul(1 << identify.logical_block_size_shift)
            .ok_or(NamespaceError::CapacityOverflow {
                size_in_logical_blocks: identify.size_in_logical_blocks,
                logical_block_size_shift: identify.logical_block_size_shift,
            })?;
        Namespace::new(
            capacity_bytes,
            unit_size_bytes,
            blocks_per_transfer,
            page_size,
        )
    }

    /// The namespace's capacity in bytes, the word [`IdentifyNamespace::capacity_bytes`] uses for
    /// the same quantity.
    pub fn capacity_bytes(&self) -> u64 {
        self.capacity_bytes
    }

    /// The bytes one transfer moves, which every block number on this value counts in.
    pub fn unit_size_bytes(&self) -> u64 {
        self.unit_size_bytes
    }

    /// The logical blocks one transfer unit covers.
    pub fn blocks_per_transfer(&self) -> u16 {
        self.blocks_per_transfer
    }

    /// The memory page size the controller was enabled with, which every transfer's pointers use.
    pub fn page_size(&self) -> PageSize {
        self.memory_page
    }

    /// **Is `block` a whole transfer unit inside this namespace?** A driver's own bounds check,
    /// run before a command is built rather than left to the controller's status field, because a
    /// driver that asks for an LBA past the end learns about it far from where it computed it.
    ///
    /// `false` for any `block` whose transfer would run past [`Namespace::capacity_bytes`], and for
    /// one whose end overflows a `u64`.
    pub fn holds_whole_block(&self, block: u64) -> bool {
        match block
            .checked_add(1)
            .and_then(|end_block| end_block.checked_mul(self.unit_size_bytes))
        {
            Some(end) => end <= self.capacity_bytes,
            None => false,
        }
    }

    /// **The NVM command for one whole-block transfer**, built from `block`, the transfer unit's
    /// number, and the buffer at device address `data_physical_address`.
    ///
    /// `command_id` and `namespace_id` go to the command as they are, and `direction` picks
    /// [`Command::read`] or [`Command::write`]. The buffer is described by a pointer pair in pages
    /// of [`Namespace::page_size`] ([`physical_region_page_pair`]).
    ///
    /// # Errors
    ///
    /// - [`TransferCommandError::BlockOutsideNamespace`] when `block` is not a whole transfer unit
    ///   inside the namespace ([`Namespace::holds_whole_block`]).
    /// - [`TransferCommandError::PhysicalRegionPage`] when the buffer cannot be described by a
    ///   pointer pair: one that touches more than two pages, which a page-aligned buffer with
    ///   [`Namespace::unit_size_bytes`] at most twice the page size never does, or one that runs past
    ///   the 64-bit address space.
    pub fn transfer_command(
        &self,
        command_id: CommandId,
        namespace_id: u32,
        block: u64,
        data_physical_address: VirtualDeviceAddress,
        direction: Direction,
    ) -> Result<Command, TransferCommandError> {
        if !self.holds_whole_block(block) {
            return Err(TransferCommandError::BlockOutsideNamespace {
                block,
                unit_size_bytes: self.unit_size_bytes,
                capacity_bytes: self.capacity_bytes,
            });
        }
        // `holds_whole_block` bounds `(block + 1) * unit_size_bytes` by the capacity, and `unit_size_bytes`
        // is a whole multiple of `blocks_per_transfer`, so this product is at most the capacity
        // too and cannot wrap.
        let starting_logical_block = block * u64::from(self.blocks_per_transfer);
        let pages = physical_region_page_pair(
            data_physical_address,
            self.unit_size_bytes,
            self.memory_page,
        )
        .map_err(TransferCommandError::PhysicalRegionPage)?;
        let build = match direction {
            Direction::Read => Command::read,
            Direction::Write => Command::write,
        };
        Ok(build(
            command_id,
            namespace_id,
            starting_logical_block,
            self.blocks_per_transfer,
            pages,
        ))
    }
}

/// **A transfer [`Namespace::transfer_command`] refuses to build.** Each variant carries the
/// values it refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum TransferCommandError {
    /// The transfer unit `block` does not lie wholly inside the namespace.
    BlockOutsideNamespace {
        /// The transfer unit asked for.
        block: u64,
        /// The bytes one transfer unit covers.
        unit_size_bytes: u64,
        /// The namespace's capacity in bytes.
        capacity_bytes: u64,
    },
    /// The buffer cannot be described by a pointer pair.
    PhysicalRegionPage(PhysicalRegionPageError),
}

impl core::fmt::Display for TransferCommandError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            TransferCommandError::BlockOutsideNamespace {
                block,
                unit_size_bytes,
                capacity_bytes,
            } => write!(
                formatter,
                "block {block} of {unit_size_bytes} bytes does not lie wholly inside a namespace of \
                 {capacity_bytes} bytes"
            ),
            TransferCommandError::PhysicalRegionPage(_) => {
                formatter.write_str("the transfer buffer cannot be described by a pointer pair")
            }
        }
    }
}

impl core::error::Error for TransferCommandError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            TransferCommandError::BlockOutsideNamespace { .. } => None,
            TransferCommandError::PhysicalRegionPage(error) => Some(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::{NON_VOLATILE_MEMORY_READ, NON_VOLATILE_MEMORY_WRITE};
    use crate::identify::parse_identify_namespace;

    const FOUR_KIBIBYTES: PageSize = match PageSize::new(4096) {
        Ok(page_size) => page_size,
        Err(_) => panic!("4 KiB is a page size"),
    };

    /// The last block of the namespace is servable and the one after it is not, which is the
    /// check that keeps an out-of-range request from becoming a command the controller answers
    /// with a status the caller has to decode backwards.
    #[test]
    fn a_transfer_command_refuses_a_block_the_namespace_does_not_have() {
        const SIZE_BYTES: u64 = 8 * 1024 * 1024;
        const LAST: u64 = SIZE_BYTES / 4096 - 1;
        let namespace = Namespace::new(SIZE_BYTES, 4096, 8, FOUR_KIBIBYTES).unwrap();
        assert!(namespace.holds_whole_block(LAST));
        assert!(!namespace.holds_whole_block(LAST + 1));
        assert!(
            !namespace.holds_whole_block(u64::MAX),
            "no overflow, no wrap-around"
        );

        // And the command the last block produces addresses the LBA the geometry says it should.
        let command = namespace
            .transfer_command(
                CommandId::new(7),
                1,
                LAST,
                VirtualDeviceAddress::new(0x4001_5000),
                Direction::Read,
            )
            .expect("the last block is servable");
        assert_eq!(
            command.as_dwords()[0] & 0xff,
            NON_VOLATILE_MEMORY_READ as u32
        );
        assert_eq!(
            command.as_dwords()[10] as u64 | (command.as_dwords()[11] as u64) << 32,
            LAST * 8
        );
        assert_eq!(
            namespace.transfer_command(
                CommandId::new(7),
                1,
                LAST + 1,
                VirtualDeviceAddress::new(0x4001_5000),
                Direction::Read
            ),
            Err(TransferCommandError::BlockOutsideNamespace {
                block: LAST + 1,
                unit_size_bytes: 4096,
                capacity_bytes: SIZE_BYTES
            })
        );
        // An unaligned buffer of one page straddles two pages, which a pair still describes.
        assert_eq!(
            namespace.transfer_command(
                CommandId::new(7),
                1,
                0,
                VirtualDeviceAddress::new(0x4001_5800),
                Direction::Read
            ),
            Ok(Command::read(
                CommandId::new(7),
                1,
                0,
                8,
                physical_region_page_pair(
                    VirtualDeviceAddress::new(0x4001_5800),
                    4096,
                    FOUR_KIBIBYTES
                )
                .unwrap()
            ))
        );
        // An unaligned buffer of two pages straddles three, which needs a list this builder does
        // not make.
        let wide = Namespace::new(SIZE_BYTES, 8192, 16, FOUR_KIBIBYTES).unwrap();
        assert_eq!(
            wide.transfer_command(
                CommandId::new(7),
                1,
                0,
                VirtualDeviceAddress::new(0x4001_5800),
                Direction::Read
            ),
            Err(TransferCommandError::PhysicalRegionPage(
                PhysicalRegionPageError::NeedsList { pages: 3 }
            ))
        );
    }

    /// `Direction::Write` builds the write opcode over the same block and pages a read would use,
    /// so the two directions differ in the opcode alone.
    #[test]
    fn the_direction_picks_the_opcode_and_nothing_else() {
        let namespace = Namespace::new(8 << 20, 4096, 8, FOUR_KIBIBYTES).unwrap();
        let read = namespace
            .transfer_command(
                CommandId::new(7),
                1,
                3,
                VirtualDeviceAddress::new(0x4001_5000),
                Direction::Read,
            )
            .unwrap();
        let write = namespace
            .transfer_command(
                CommandId::new(7),
                1,
                3,
                VirtualDeviceAddress::new(0x4001_5000),
                Direction::Write,
            )
            .unwrap();
        assert_eq!(read.as_dwords()[0] & 0xff, NON_VOLATILE_MEMORY_READ as u32);
        assert_eq!(
            write.as_dwords()[0] & 0xff,
            NON_VOLATILE_MEMORY_WRITE as u32
        );
        assert_eq!(read.as_dwords()[1..], write.as_dwords()[1..]);
        assert_eq!(read.as_dwords()[0] >> 8, write.as_dwords()[0] >> 8);
    }

    /// The constructor refuses the geometries that name no logical block size, and keeps the
    /// three facts it accepts.
    #[test]
    fn new_refuses_a_unit_that_names_no_logical_block_size() {
        assert_eq!(
            Namespace::new(8 << 20, 0, 8, FOUR_KIBIBYTES),
            Err(NamespaceError::ZeroUnitBytes)
        );
        assert_eq!(
            Namespace::new(8 << 20, 4096, 0, FOUR_KIBIBYTES),
            Err(NamespaceError::ZeroBlocksPerTransfer)
        );
        assert_eq!(
            Namespace::new(8 << 20, 4096, 3, FOUR_KIBIBYTES),
            Err(NamespaceError::UnitNotDivisible {
                unit_size_bytes: 4096,
                blocks_per_transfer: 3
            })
        );
        let namespace = Namespace::new(8 << 20, 4096, 8, FOUR_KIBIBYTES).unwrap();
        assert_eq!(namespace.capacity_bytes(), 8 << 20);
        assert_eq!(namespace.unit_size_bytes(), 4096);
        assert_eq!(namespace.blocks_per_transfer(), 8);
        assert_eq!(namespace.page_size(), FOUR_KIBIBYTES);
    }

    /// Each refusal prints what it refused, and a pointer refusal names its cause as its source.
    #[test]
    fn each_transfer_refusal_prints_what_it_refused() {
        extern crate std;
        use core::error::Error;
        use std::string::ToString;
        let outside = TransferCommandError::BlockOutsideNamespace {
            block: 2048,
            unit_size_bytes: 4096,
            capacity_bytes: 8 << 20,
        };
        assert_eq!(
            outside.to_string(),
            "block 2048 of 4096 bytes does not lie wholly inside a namespace of 8388608 bytes"
        );
        assert!(outside.source().is_none());
        let pointer =
            TransferCommandError::PhysicalRegionPage(PhysicalRegionPageError::EmptyTransfer);
        assert_eq!(
            pointer.to_string(),
            "the transfer buffer cannot be described by a pointer pair"
        );
        assert_eq!(
            pointer.source().map(|source| source.to_string()),
            Some(PhysicalRegionPageError::EmptyTransfer.to_string())
        );
    }

    /// The Identify answer fixes the capacity and the block count; a unit that is not a whole
    /// number of logical blocks, and a capacity past `u64`, are refused rather than wrapped.
    #[test]
    fn from_identify_reads_the_geometry_and_refuses_what_it_cannot_serve() {
        let mut structure = [0u8; 4096];
        structure[0..8].copy_from_slice(&0x4000u64.to_le_bytes()); // 16384 blocks
        structure[130] = 9; // 512-byte logical blocks
        let identify = parse_identify_namespace(&structure).unwrap();
        let namespace = Namespace::from_identify(&identify, 4096, FOUR_KIBIBYTES).unwrap();
        assert_eq!(namespace.capacity_bytes(), 0x4000 * 512);
        assert_eq!(namespace.unit_size_bytes(), 4096);
        assert_eq!(namespace.blocks_per_transfer(), 8);
        assert_eq!(
            Namespace::from_identify(&identify, 1000, FOUR_KIBIBYTES),
            Err(NamespaceError::UnitNotWholeLogicalBlocks {
                unit_size_bytes: 1000,
                logical_block_size_bytes: 512
            })
        );

        structure[0..8].copy_from_slice(&(u64::MAX >> 8).to_le_bytes()); // past u64 in bytes
        let identify = parse_identify_namespace(&structure).unwrap();
        assert_eq!(
            Namespace::from_identify(&identify, 4096, FOUR_KIBIBYTES),
            Err(NamespaceError::CapacityOverflow {
                size_in_logical_blocks: u64::MAX >> 8,
                logical_block_size_shift: 9
            })
        );
        structure[0..8].copy_from_slice(&(u64::MAX >> 9).to_le_bytes()); // exactly fits
        let identify = parse_identify_namespace(&structure).unwrap();
        assert_eq!(
            Namespace::from_identify(&identify, 4096, FOUR_KIBIBYTES)
                .unwrap()
                .capacity_bytes(),
            (u64::MAX >> 9) << 9
        );
    }
}
