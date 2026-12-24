//! Fuzz the Identify namespace parse with an arbitrary structure, as a hostile or broken controller
//! would return it.
//!
//! The input's first 32 bytes choose what a driver asks next (a block number, a buffer address, a
//! direction, a transfer unit of any size), and the rest is the structure. The target holds the
//! parse to what it promises: `parse_identify_namespace` accepts only a shift of 9 to 12 with no
//! metadata, refuses a structure shorter than 384 bytes as truncated, and refuses anything else
//! with the shift it saw; a 4096-byte unit always covers 1 to 8 logical blocks. The namespace built from the answer is refused only when its
//! capacity in bytes would wrap, and builds a transfer command only for a block it holds. Any other
//! unit, including one of 65536 logical blocks or more, either covers a nonzero count of whole
//! blocks that a transfer command can carry, or is refused.

#![no_main]

use libfuzzer_sys::fuzz_target;
use memory_address_kinds::VirtualDeviceAddress;
use non_volatile_memory_express::{
    CommandId, Direction, IdentifyError, Namespace, NamespaceError, PageSize, TransferCommandError,
    parse_identify_namespace,
};

/// The transfer unit this crate serves: one 4096-byte block.
const UNIT: u64 = 4096;

fuzz_target!(|data: &[u8]| {
    let Some((request, structure)) = data.split_at_checked(32) else {
        return;
    };
    let word = |at: usize| u64::from_le_bytes(request[at..at + 8].try_into().unwrap());
    let (block, address, flags, any_unit) = (word(0), word(8), word(16), word(24));

    let namespace = match parse_identify_namespace(structure) {
        Ok(namespace) => namespace,
        Err(IdentifyError::Truncated {
            length_bytes,
            needed_bytes,
            ..
        }) => {
            assert!(
                length_bytes == structure.len()
                    && length_bytes < needed_bytes
                    && needed_bytes == 384
            );
            return;
        }
        Err(IdentifyError::FormatIndexOutOfRange {
            index, last_index, ..
        }) => {
            assert!(structure.len() >= 384 && index > last_index && last_index == structure[25]);
            return;
        }
        Err(IdentifyError::UnsupportedLogicalBlockSize {
            logical_block_size_shift,
            ..
        }) => {
            assert!(!(9..=12).contains(&logical_block_size_shift));
            return;
        }
        Err(IdentifyError::MetadataNotSupported {
            metadata_size_bytes,
            logical_block_size_shift,
            ..
        }) => {
            assert!(metadata_size_bytes != 0 && (9..=12).contains(&logical_block_size_shift));
            return;
        }
        Err(error) => panic!("an error the parse does not document: {error}"),
    };
    assert!(structure.len() >= 384);
    assert!((9..=12).contains(&namespace.logical_block_size_shift));
    assert_eq!(
        namespace.size_in_logical_blocks,
        u64::from_le_bytes(structure[0..8].try_into().unwrap())
    );

    let per_transfer = namespace
        .blocks_per_transfer(UNIT)
        .expect("every accepted shift divides a 4096-byte unit");
    assert!((1..=8).contains(&per_transfer));
    assert_eq!(
        namespace.blocks_per_transfer(0),
        Err(NamespaceError::ZeroUnitBytes)
    );

    let capacity_fits = namespace
        .size_in_logical_blocks
        .checked_mul(1 << namespace.logical_block_size_shift)
        .is_some();
    let direction = if flags & (1 << 63) != 0 {
        Direction::Write
    } else {
        Direction::Read
    };
    let page_size = PageSize::new(UNIT).expect("4096 bytes is a page size");
    match Namespace::from_identify(&namespace, UNIT, page_size) {
        Ok(device) => {
            assert!(capacity_fits, "a namespace whose capacity wraps a u64");
            assert_eq!(device.blocks_per_transfer(), per_transfer);
            let held = device.holds_whole_block(block);
            let command = device.transfer_command(
                CommandId::new(flags as u16),
                (flags >> 16) as u32,
                block,
                VirtualDeviceAddress::new(address),
                direction,
            );
            match command {
                Ok(_) => assert!(held, "a command for a block the namespace does not hold"),
                Err(TransferCommandError::BlockOutsideNamespace { block: refused, .. }) => {
                    assert!(!held && refused == block, "refused a block it holds");
                }
                Err(_) => assert!(held, "a pointer refusal for a block it does not hold"),
            }
            if held && address & (UNIT - 1) == 0 {
                assert!(command.is_ok(), "a held, aligned block built no command");
            }
        }
        Err(error) => assert!(
            !capacity_fits && matches!(error, NamespaceError::CapacityOverflow { .. }),
            "refused a namespace it can serve: {error}"
        ),
    }

    // A unit of any size, and the two either side of the largest count a command carries. The
    // fuzzer would rarely land on those by chance, so they are asked every time.
    let shift = namespace.logical_block_size_shift;
    let largest = u64::from(u16::MAX) << shift;
    for unit in [any_unit, largest, largest + (1 << shift)] {
        let whole = unit != 0 && unit & ((1 << shift) - 1) == 0;
        let fits = unit >> shift <= u64::from(u16::MAX);
        match namespace.blocks_per_transfer(unit) {
            Ok(count) => {
                assert!(whole && fits, "a count for a unit it cannot serve");
                assert!(count >= 1);
                assert_eq!(u64::from(count) << shift, unit, "a truncated count");
                // The count reaches the command builders, which refuse a zero, and must not
                // panic for any block or address.
                if let Ok(device) = Namespace::from_identify(&namespace, unit, page_size) {
                    assert_eq!(device.blocks_per_transfer(), count);
                    let command_id = CommandId::new(1);
                    let _ = device.transfer_command(
                        command_id,
                        1,
                        block,
                        VirtualDeviceAddress::new(address),
                        direction,
                    );
                }
            }
            Err(error) => assert!(!(whole && fits), "refused a unit it can serve: {error}"),
        }
    }
});
