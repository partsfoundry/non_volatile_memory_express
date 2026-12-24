//! Machine-checked proofs (`cargo kani`).
//!
//! The ring arithmetic runs forever against a device that writes into the same memory, so the
//! properties proved are the ones a lapped or hostile ring could otherwise erode: indices stay
//! inside the ring for every reachable state, the phase discipline is exactly one flip per lap,
//! the doorbell and PRP arithmetic is total (no register value the controller reports can make an
//! offset computation panic or two doorbells collide), no transfer command addresses a block
//! outside its namespace, and the two decoders of words the controller writes (the capabilities
//! register and the completion status) read exactly the bits the specification gives them.

use memory_address_kinds::VirtualDeviceAddress;

use crate::*;

/// Falsification: replayable `falsifications/verification.completion_pop_stays_in_bounds_and_flips_only_at_the_wrap.patch`
/// **The completion head stays in bounds and flips the phase exactly at the wrap**, for every
/// reachable state, not just the ones a test happened to walk.
#[kani::proof]
fn completion_pop_stays_in_bounds_and_flips_only_at_the_wrap() {
    let entries: u16 = kani::any();
    let head: u16 = kani::any();
    let phase: bool = kani::any();
    kani::assume(entries >= 2 && head < entries);
    let mut queue = CompletionQueue {
        entries,
        head,
        phase,
    };
    let popped = queue.pop();
    assert!(queue.head < entries);
    assert_eq!(popped, queue.head);
    // The head advanced by exactly one, modulo the ring. Without this the two assertions above
    // hold for a pop that wraps one slot early (or late by a lap), which a device writing
    // completions into every slot would then never be read from.
    assert_eq!(
        u32::from(queue.head),
        (u32::from(head) + 1) % u32::from(entries)
    );
    // The phase flipped if and only if the head wrapped to zero.
    kani::assert(
        (queue.phase != phase) == (queue.head == 0),
        "the phase flips exactly when the head wraps to zero",
    );
}

/// Falsification: replayable `falsifications/verification.submission_push_stays_in_bounds.patch`
/// **A submission push lands in bounds from any state, and refuses exactly when the ring is
/// full.** A full ring answers `None` and changes nothing; any other ring hands back a slot inside
/// it and leaves a legal tail, which is the doorbell value the caller writes.
#[kani::proof]
fn submission_push_stays_in_bounds() {
    let entries: u16 = kani::any();
    let tail: u16 = kani::any();
    let head: u16 = kani::any();
    kani::assume(entries >= 2 && tail < entries && head < entries);
    let full = (tail + 1) % entries == head;
    let mut queue = SubmissionQueue {
        entries,
        tail,
        head,
    };
    let before = queue.duplicate();
    match queue.push() {
        Some(slot) => {
            assert!(!full);
            assert!(slot < entries);
            assert!(queue.tail() < entries);
        }
        None => {
            assert!(full);
            assert_eq!(queue, before);
        }
    }
}

/// Falsification: replayable `falsifications/verification.distinct_doorbells_never_collide.patch`
/// **No two doorbells collide**, for any queue ids and any stride the controller can report:
/// distinct (queue, role) pairs always compute distinct offsets, so a tail write can never
/// land on a head register. This is the arithmetic the caller's volatile writes trust.
#[kani::proof]
fn distinct_doorbells_never_collide() {
    let first_queue_id: u16 = kani::any();
    let other_queue_id: u16 = kani::any();
    let first_role = if kani::any() {
        Doorbell::SubmissionTail
    } else {
        Doorbell::CompletionHead
    };
    let other_role = if kani::any() {
        Doorbell::SubmissionTail
    } else {
        Doorbell::CompletionHead
    };
    let capabilities = Capabilities::new(kani::any());
    if (first_queue_id, first_role) != (other_queue_id, other_role) {
        assert!(
            capabilities.doorbell(first_queue_id, first_role)
                != capabilities.doorbell(other_queue_id, other_role)
        );
    }
}

/// Falsification: replayable `falsifications/verification.physical_region_page_pair_is_total_and_page_disciplined.patch`
/// **PRP construction is total and never spans more pages than it names.** For any base,
/// length and page size up to 64 KiB, `physical_region_page_pair` either refuses or returns a pair
/// whose two pointers cover the whole transfer: the second entry is zero exactly when one page
/// suffices, and is page-aligned whenever it is used (the specification's requirement on every
/// pointer after the first).
#[kani::proof]
fn physical_region_page_pair_is_total_and_page_disciplined() {
    let base = kani::any::<VirtualDeviceAddress>();
    let length: u64 = kani::any();
    let shift: u32 = kani::any();
    kani::assume((12..=16).contains(&shift));
    let page = 1u64 << shift;
    let page_size = PageSize::new(page).unwrap();
    if let Ok(pair) = physical_region_page_pair(base, length, page_size) {
        assert_eq!(pair.first_entry, base);
        let offset = base.get() & (page - 1);
        if offset + length <= page {
            kani::assert(
                pair.second_entry.get() == 0,
                "a one-page transfer has no second page entry",
            );
        } else {
            assert_eq!(pair.second_entry.get() & (page - 1), 0);
            assert_eq!(pair.second_entry.get(), (base.get() & !(page - 1)) + page);
        }
    }
}

/// Falsification: replayable `falsifications/verification.a_page_list_names_exactly_the_pages_after_the_first.patch`
/// **A PRP list names exactly the transfer's pages after the first, each page-aligned, and stays
/// in its own page.** For any base, length, list address and page size up to 16 KiB, and a list of
/// four slots, `physical_region_page_list` either refuses with the list unchanged, returns the
/// pair for a transfer of one or two pages with the list unchanged, or points PRP2 at the list and
/// fills its first slots with the following pages in order: the last named page holds the
/// transfer's last byte, no slot past them is written, and the entries end inside the list's page.
#[kani::proof]
#[kani::unwind(5)]
fn a_page_list_names_exactly_the_pages_after_the_first() {
    let base = kani::any::<VirtualDeviceAddress>();
    let length: u64 = kani::any();
    let list_physical_address = kani::any::<VirtualDeviceAddress>();
    let shift: u32 = kani::any();
    kani::assume((12..=14).contains(&shift));
    let page = 1u64 << shift;
    let page_size = PageSize::new(page).unwrap();
    let before: [VirtualDeviceAddress; 4] = kani::any();
    let mut list = before;
    let result =
        physical_region_page_list(base, length, page_size, &mut list, list_physical_address);
    let Ok(pair) = result else {
        assert!(list.iter().zip(before.iter()).all(|(new, old)| new == old));
        return;
    };
    assert_eq!(pair.first_entry, base);
    let offset = base.get() & (page - 1);
    let span = offset + length;
    if span <= 2 * page {
        assert_eq!(Ok(pair), physical_region_page_pair(base, length, page_size));
        assert!(list.iter().zip(before.iter()).all(|(new, old)| new == old));
        return;
    }
    assert_eq!(pair.second_entry, list_physical_address);
    assert_eq!(list_physical_address.get() % 8, 0);
    let entries = span.div_ceil(page) - 1;
    assert!(entries <= 4);
    // The entries end inside the page the list starts in.
    assert!((list_physical_address.get() & (page - 1)) + 8 * entries <= page);
    let first_page = base.get() & !(page - 1);
    for (slot, (&entry, &old)) in list.iter().zip(before.iter()).enumerate() {
        if (slot as u64) < entries {
            assert_eq!(entry.get() & (page - 1), 0);
            assert_eq!(entry.get(), first_page + (slot as u64 + 1) * page);
        } else {
            kani::assert(
                entry == old,
                "a page list leaves the slot after its last entry unchanged",
            );
        }
    }
    // The last named page holds the transfer's last byte, and no byte lies past it.
    // In 128 bits, since a transfer may end at the top of the address space.
    let (named, end) = (u128::from(entries * page), u128::from(span));
    assert!(named < end && end <= named + u128::from(page));
}

/// Falsification: replayable `falsifications/verification.a_transfer_command_is_only_built_for_a_block_the_namespace_has.patch`
/// **No transfer command is built for a block outside its namespace, and none overflows
/// computing one.** This is the bounds check a confined driver leans on: an input-output memory management unit (IOMMU) bounds where
/// the controller may *write*, and nothing but this bounds *which LBA* is asked for, so a
/// caller-supplied `u64` must not be able to wrap into a valid-looking address.
#[kani::proof]
fn a_transfer_command_is_only_built_for_a_block_the_namespace_has() {
    let blocks_per_transfer: u16 = kani::any();
    kani::assume((1..=8).contains(&blocks_per_transfer));
    let page_size = PageSize::new(4096).unwrap();
    let Ok(namespace) = Namespace::new(kani::any(), 4096, blocks_per_transfer, page_size) else {
        // A unit of 4096 bytes is no whole number of 3-, 5-, 6- or 7-block logical blocks.
        assert!(4096 % blocks_per_transfer != 0);
        return;
    };
    let block: u64 = kani::any();
    let data_physical_address = kani::any::<VirtualDeviceAddress>();
    kani::assume(
        data_physical_address.get() % 4096 == 0 && data_physical_address.get() < u64::MAX - 8192,
    );
    let direction = if kani::any() {
        Direction::Read
    } else {
        Direction::Write
    };
    let command_id = CommandId::new(1);
    if namespace
        .transfer_command(command_id, 1, block, data_physical_address, direction)
        .is_ok()
    {
        assert!(namespace.holds_whole_block(block));
        // The transfer's last byte is inside the namespace, which is the property
        // `holds_whole_block` exists to state and the one a wrap would quietly break.
        assert!((block + 1) * 4096 <= namespace.capacity_bytes());
    }
}

/// Falsification: replayable `falsifications/verification.a_transfer_command_names_only_logical_blocks_the_namespace_has.patch`
/// **Every logical block a transfer command names lies inside the namespace.** The byte bound
/// above is stated in transfer units; the command itself carries a starting logical block and a
/// count, and those are what the controller reads. For a unit of 4096 bytes and any block count
/// per unit a 512-byte to 4096-byte format gives, the last logical block an accepted command
/// names is below the namespace's logical block count, so the unit and the count cannot disagree.
#[kani::proof]
fn a_transfer_command_names_only_logical_blocks_the_namespace_has() {
    let shift: u32 = kani::any();
    kani::assume(shift <= 3);
    let blocks_per_transfer = 1u16 << shift;
    let page_size = PageSize::new(4096).unwrap();
    let namespace = Namespace::new(kani::any(), 4096, blocks_per_transfer, page_size).unwrap();
    let block: u64 = kani::any();
    let direction = if kani::any() {
        Direction::Read
    } else {
        Direction::Write
    };
    let buffer = VirtualDeviceAddress::new(0x1000);
    if let Ok(command) = namespace.transfer_command(CommandId::new(1), 1, block, buffer, direction)
    {
        let dwords = command.as_dwords();
        let starting_logical_block = u64::from(dwords[10]) | u64::from(dwords[11]) << 32;
        let blocks = u64::from(dwords[12] & 0xffff) + 1;
        assert_eq!(blocks, u64::from(blocks_per_transfer));
        let logical_block_size_bytes = 4096 / u64::from(blocks_per_transfer);
        let namespace_blocks = namespace.capacity_bytes() / logical_block_size_bytes;
        assert!(starting_logical_block + blocks <= namespace_blocks);
    }
}

/// Falsification: replayable `falsifications/verification.identify_parse_is_total_and_bounds_the_shift.patch`
/// **Identify parsing is total for any device response.** The 4096 bytes come from the
/// controller's DMA; no contents may panic the parse, and an accepted answer always carries a
/// shift the block driver's arithmetic (`blocks_per_transfer(4096)`) can serve.
#[kani::proof]
fn identify_parse_is_total_and_bounds_the_shift() {
    let data: [u8; 384] = kani::any();
    if let Ok(id) = parse_identify_namespace(&data) {
        assert!((9..=12).contains(&id.logical_block_size_shift));
        let per = id.blocks_per_transfer(4096).unwrap();
        assert!((1..=8).contains(&per));
    }
}

/// Falsification: replayable `falsifications/verification.identify_parse_accepts_exactly_the_formats_without_metadata.patch`
/// **A namespace is accepted exactly when the format in use is listed, has a served block size and
/// has no metadata**, for any device response. The format index, its bound and the entry's
/// Metadata Size and data shift are worked out here independently of the parse: `FLBAS` bits 3:0
/// plus 16 times bits 6:5, the upper part counting only when `NLBAF` + 1 + `NULBAF` exceeds 16, and
/// listed only up to `NLBAF`. So an accepted namespace never hides metadata bytes that a buffer
/// sized from its shift would lack, never reads another format's entry, and bits 4 and 7 of
/// `FLBAS` decide nothing.
#[kani::proof]
fn identify_parse_accepts_exactly_the_formats_without_metadata() {
    let data: [u8; 384] = kani::any();
    let (lower, upper) = (data[26] % 16, data[26] / 32 % 4);
    let total_formats = u32::from(data[25]) + 1 + u32::from(data[82]);
    let index = if total_formats <= 16 {
        lower
    } else {
        lower + 16 * upper
    };
    let parsed = parse_identify_namespace(&data);
    if index > data[25] {
        assert_eq!(
            parsed,
            Err(IdentifyError::FormatIndexOutOfRange {
                index,
                last_index: data[25]
            })
        );
        return;
    }
    let entry = 128 + 4 * usize::from(index);
    let metadata = u16::from_le_bytes([data[entry], data[entry + 1]]);
    let shift = data[entry + 2];
    kani::assert(
        parsed.is_ok() == (metadata == 0 && (9..=12).contains(&shift)),
        "a namespace parses only when its format has no metadata and a served block size",
    );
    match parsed {
        Ok(id) => assert_eq!(id.logical_block_size_shift, u32::from(shift)),
        Err(error) if (9..=12).contains(&shift) => assert_eq!(
            error,
            IdentifyError::MetadataNotSupported {
                metadata_size_bytes: metadata,
                logical_block_size_shift: shift
            }
        ),
        Err(error) => assert_eq!(
            error,
            IdentifyError::UnsupportedLogicalBlockSize {
                logical_block_size_shift: shift
            }
        ),
    }
}

/// Falsification: replayable `falsifications/verification.identify_controller_parse_is_total_and_reads_its_bytes.patch`
/// **Identify Controller parsing is total for any device response and reads the specified
/// bytes.** No contents of the structure panic the parse, an answer long enough to reach the
/// namespace count is always accepted, the transfer limit is byte 77 and the namespace count bytes
/// 516 to 519 little-endian, and the limit in bytes is the minimum page shifted by the exponent,
/// never less than one page, or `u64::MAX` when the controller states none or it does not fit.
#[kani::proof]
fn identify_controller_parse_is_total_and_reads_its_bytes() {
    let data: [u8; 520] = kani::any();
    let length: usize = kani::any();
    kani::assume(length <= data.len());
    let parsed = parse_identify_controller(&data[..length]);
    let Ok(controller) = parsed else {
        assert!(length < 520);
        assert_eq!(
            parsed,
            Err(IdentifyError::Truncated {
                length_bytes: length,
                needed_bytes: 520
            })
        );
        return;
    };
    kani::assert(
        controller.maximum_data_transfer_page_shift == data[77],
        "the maximum data transfer page shift comes from byte 77",
    );
    assert_eq!(
        controller.maximum_namespace_id,
        u32::from_le_bytes([data[516], data[517], data[518], data[519]])
    );

    let page_shift: u32 = kani::any();
    kani::assume((12..=27).contains(&page_shift));
    let limit = controller.maximum_data_transfer_size_bytes(1 << page_shift);
    let exponent = u32::from(data[77]);
    if exponent == 0 || exponent + page_shift >= 64 {
        assert_eq!(limit, u64::MAX);
    } else {
        assert_eq!(limit, 1 << (exponent + page_shift));
    }
}

/// Falsification: replayable `falsifications/verification.capabilities_decode_is_total_and_reads_the_specified_bits.patch`
/// **The capabilities decoder is total and reads exactly the specification's bit positions**, for
/// any 64-bit register value a controller may report. Each field lies in the range its width
/// allows (the queue depth from 1 to 65536, the doorbell stride below 16, the page size a power of
/// two from 4 KiB to 128 MiB), and each equals the bits at its place in the register, so a shift
/// or mask moved by one bit is caught.
#[kani::proof]
fn capabilities_decode_is_total_and_reads_the_specified_bits() {
    let register: u64 = kani::any();
    let capabilities = Capabilities::new(register);
    assert_eq!(capabilities.raw(), register);

    let depth = capabilities.maximum_queue_entries();
    assert!((1..=65_536).contains(&depth));
    assert_eq!(u64::from(depth), (register & 0xffff) + 1);

    assert!(capabilities.doorbell_stride_exponent() <= 15);
    assert_eq!(
        u64::from(capabilities.doorbell_stride_exponent()),
        (register >> 32) & 0xf
    );

    assert!(capabilities.timeout_in_500_millisecond_units() <= 255);
    assert_eq!(
        u64::from(capabilities.timeout_in_500_millisecond_units()),
        (register >> 24) & 0xff
    );

    let page = capabilities.minimum_page_size_bytes();
    assert!(page.is_power_of_two());
    assert!((4096..=1u64 << 27).contains(&page));
    assert_eq!(page.trailing_zeros() as u64, 12 + ((register >> 48) & 0xf));

    let page = capabilities.maximum_page_size_bytes();
    assert!(page.is_power_of_two());
    assert!((4096..=1u64 << 27).contains(&page));
    assert_eq!(page.trailing_zeros() as u64, 12 + ((register >> 52) & 0xf));
}

/// Falsification: replayable `falsifications/verification.controller_configuration_round_trips_the_page_size.patch`
/// **The configuration word carries exactly the page size it was asked for.** For any byte count,
/// `PageSize::new` accepts exactly when the count is a power of two from 4 KiB to 128 MiB, and
/// `enabled_controller_configuration`'s Memory Page Size field (bits 7:10) decodes back to that
/// count, with the enable bit and the two entry sizes set and no other bit. Every page size a
/// capabilities register names as its minimum or its maximum is one `PageSize::new` accepts.
#[kani::proof]
fn controller_configuration_round_trips_the_page_size() {
    let page_size_bytes: u64 = kani::any();
    let nameable =
        page_size_bytes.is_power_of_two() && (4096..=1u64 << 27).contains(&page_size_bytes);
    match PageSize::new(page_size_bytes) {
        Ok(page_size) => {
            assert!(nameable);
            assert_eq!(page_size.size_bytes(), page_size_bytes);
            let configuration = enabled_controller_configuration(page_size);
            kani::assert(
                (1u64 << (12 + ((configuration >> 7) & 0xf))) == page_size_bytes,
                "the encoded page size decodes to the page size",
            );
            assert_eq!(configuration & !(0xf << 7), 0x0046_0001);
        }
        Err(_) => assert!(!nameable),
    }

    let capabilities = Capabilities::new(kani::any());
    assert!(PageSize::new(capabilities.minimum_page_size_bytes()).is_ok());
    assert!(PageSize::new(capabilities.maximum_page_size_bytes()).is_ok());
}

/// Falsification: replayable `falsifications/verification.admin_queue_attributes_round_trip_the_two_sizes.patch`
/// **The admin queue sizes reach the controller as the counts the driver built its rings with.**
/// For any two counts from 2 to 4096, the submission size decodes from bits 0:11 and the
/// completion size from bits 16:27, each plus one, back to the count asked for, and no reserved
/// bit is set. A ring the driver builds with the same count therefore wraps where the controller's
/// does.
#[kani::proof]
fn admin_queue_attributes_round_trip_the_two_sizes() {
    let submission_entries: u16 = kani::any();
    let completion_entries: u16 = kani::any();
    kani::assume((2..=4096).contains(&submission_entries));
    kani::assume((2..=4096).contains(&completion_entries));
    let attributes = admin_queue_attributes(submission_entries, completion_entries);
    assert_eq!((attributes & 0xfff) + 1, submission_entries as u32);
    kani::assert(
        (((attributes >> 16) & 0xfff) + 1) == completion_entries as u32,
        "the completion queue size survives packing",
    );
    assert_eq!(attributes & 0xf000_f000, 0);
}

/// Falsification: replayable `falsifications/verification.a_shutdown_notification_changes_only_its_field.patch`
/// **A shutdown notification is normal and touches nothing else.** For any configuration word the
/// driver last wrote, `controller_configuration_with_shutdown_notification` leaves Shutdown Notification (bits
/// 14:15) at 01b, the normal notification, whatever the field held before (an abrupt 10b or the
/// reserved 11b included), and keeps every other bit, so the enable bit, the page size and the
/// entry sizes stay as they were. The two Shutdown Status bits lie in the field the specification
/// gives them (bits 2:3) and share no bit with the ready or fatal bit.
#[kani::proof]
fn a_shutdown_notification_changes_only_its_field() {
    let configuration: u32 = kani::any();
    let shutdown = controller_configuration_with_shutdown_notification(configuration);
    kani::assert(
        ((shutdown >> 14) & 0b11) == 0b01,
        "the shutdown notification field is normal",
    );
    assert_eq!(shutdown & !(0b11 << 14), configuration & !(0b11 << 14));

    let status = CONTROLLER_STATUS_SHUTDOWN_OCCURRING | CONTROLLER_STATUS_SHUTDOWN_COMPLETE;
    assert_eq!(status, 0b11 << 2);
    assert_eq!(
        status & (CONTROLLER_STATUS_READY | CONTROLLER_STATUS_FATAL),
        0
    );
}

/// Falsification: replayable `falsifications/verification.completion_decode_is_total_and_rebuilds_double_word_three.patch`
/// **The completion status decoder is total and reads exactly the specification's bit
/// positions**, for any four dwords a controller may write. The status field is the 15 bits above
/// the phase tag, the phase tag is bit 16, and together with the command identifier they rebuild
/// dword 3 exactly, so no bit of it is dropped, doubled or read from the wrong place. A zero
/// status is success, and only an all-zero field is.
#[kani::proof]
fn completion_decode_is_total_and_rebuilds_double_word_three() {
    let dwords: [u32; 4] = kani::any();
    let completion = Completion::from_dwords(dwords);

    assert!(completion.status < 1 << 15);
    let rebuilt = u32::from(completion.command_id.get())
        | u32::from(completion.phase) << 16
        | u32::from(completion.status) << 17;
    assert_eq!(rebuilt, dwords[3]);
    assert_eq!(completion.status == 0, dwords[3] >> 17 == 0);

    assert_eq!(completion.result, dwords[0]);
    assert_eq!(
        u32::from(completion.submission_queue_head)
            | u32::from(completion.submission_queue_id) << 16,
        dwords[2]
    );
}

/// Falsification: replayable `falsifications/verification.completion_status_parts_rebuild_the_status_field.patch`
/// **Each part of a completion's status reads its own bits and no others**, for any dword 3 a
/// controller may write. The status code (8 bits), the code type (3), the retry delay (2), More
/// and Do Not Retry lie in the ranges their widths allow and, shifted back to their places,
/// rebuild the 15-bit field exactly, so no part reads a neighbor's bit. Success is exactly an
/// all-zero field, and the phase tag read from dword 3 alone, before the rest of the entry, is the
/// one the full decode gives.
#[kani::proof]
fn completion_status_parts_rebuild_the_status_field() {
    let double_word_three: u32 = kani::any();
    let completion = Completion::from_dwords([0, 0, 0, double_word_three]);

    assert!(completion.status_code_type() < 1 << 3);
    assert!(completion.command_retry_delay_selector() < 1 << 2);
    let rebuilt = u16::from(completion.status_code())
        | u16::from(completion.status_code_type()) << 8
        | u16::from(completion.command_retry_delay_selector()) << 11
        | u16::from(completion.has_more_status_information()) << 13
        | u16::from(completion.is_retry_refused()) << 14;
    kani::assert(
        rebuilt == completion.status,
        "the decoded status parts rebuild the status field",
    );
    assert_eq!(completion.is_success(), double_word_three >> 17 == 0);
    assert_eq!(
        Completion::is_phase_tag_set(double_word_three),
        completion.phase
    );
}

/// Falsification: replayable `falsifications/verification.no_command_identifier_releases_twice.patch`
/// **No command identifier releases twice, and none is acquired while in flight.** For any set of
/// identifiers in flight and any identifier a completion carries, `release` succeeds exactly when
/// that identifier is in flight, and then frees it alone, so a second completion for it is
/// refused; a refused release changes nothing. `acquire` hands out an identifier that was free, marks
/// only that one, and refuses exactly when the set is full. Two words, so that an identifier in
/// the second word and one beyond the set are both reached.
#[kani::proof]
fn no_command_identifier_releases_twice() {
    let words: [u64; 2] = kani::any();
    let start = CommandIdSet::<2> { words };
    let command_id = CommandId::new(kani::any());

    let mut ids = CommandIdSet::<2> { words };
    match ids.release(command_id) {
        Ok(()) => {
            assert!(start.contains(command_id));
            assert!(!ids.contains(command_id));
            assert_eq!(ids.len() + 1, start.len());
            assert!(ids.release(command_id).is_err());
        }
        Err(error) => {
            assert!(!start.contains(command_id));
            assert_eq!(error.command_id, command_id);
            assert_eq!(ids, start);
        }
    }

    let mut ids = CommandIdSet::<2> { words };
    match ids.acquire() {
        Some(acquired) => {
            assert!(!start.contains(acquired));
            assert!(ids.contains(acquired));
            assert_eq!(ids.len(), start.len() + 1);
            let other = CommandId::new(kani::any());
            kani::assume(other != acquired);
            assert_eq!(ids.contains(other), start.contains(other));
        }
        None => {
            assert_eq!(start.len(), CommandIdSet::<2>::CAPACITY);
            assert_eq!(ids, start);
        }
    }
}

/// Falsification: replayable `falsifications/verification.record_head_accepts_only_a_head_the_controller_can_have_reached.patch`
/// **No head a controller reports can panic the submission ring or corrupt it.** For any ring
/// state and any reported head, `record_head` accepts exactly the heads that lie from the recorded
/// head forward, round the ring, to the tail, and records them; every other value is refused with
/// the ring unchanged, so a later push can never hand out a slot the controller has not read.
#[kani::proof]
fn record_head_accepts_only_a_head_the_controller_can_have_reached() {
    let entries: u16 = kani::any();
    let tail: u16 = kani::any();
    let head: u16 = kani::any();
    kani::assume(entries >= 2 && tail < entries && head < entries);
    let mut queue = SubmissionQueue {
        entries,
        tail,
        head,
    };
    let before = queue.duplicate();
    let reported: u16 = kani::any();
    let ring = u32::from(entries);
    let ahead = |slot: u16| (u32::from(slot) + ring - u32::from(head)) % ring;
    let reachable = reported < entries && ahead(reported) <= ahead(tail);
    match queue.record_head(reported) {
        Ok(()) => {
            assert!(reachable);
            assert_eq!(queue.head(), reported);
            assert_eq!(queue.tail(), tail);
        }
        Err(error) => {
            assert!(!reachable);
            assert_eq!(error.head, reported);
            assert_eq!(queue, before);
        }
    }
}

/// Falsification: replayable `falsifications/verification.blocks_per_transfer_never_truncates_the_count.patch`
/// **The blocks-per-transfer count is exact or refused, never truncated.** For any unit and any
/// shift a parse accepts, an answer is at least 1 and covers exactly `unit` bytes, so no unit can
/// wrap the 16-bit count to 0 (which the read and write builders refuse) or to a smaller transfer.
#[kani::proof]
fn blocks_per_transfer_never_truncates_the_count() {
    let unit: u64 = kani::any();
    let shift: u32 = kani::any();
    kani::assume((9..=12).contains(&shift));
    let namespace = IdentifyNamespace {
        size_in_logical_blocks: 0,
        logical_block_size_shift: shift,
    };
    match namespace.blocks_per_transfer(unit) {
        Ok(blocks) => {
            assert!(blocks >= 1);
            assert_eq!(u64::from(blocks) << shift, unit);
        }
        Err(NamespaceError::ZeroUnitBytes) => assert_eq!(unit, 0),
        Err(NamespaceError::UnitNotWholeLogicalBlocks {
            unit_size_bytes,
            logical_block_size_bytes,
        }) => {
            assert!(unit != 0 && unit % (1 << shift) != 0);
            assert_eq!(
                (unit_size_bytes, logical_block_size_bytes),
                (unit, 1 << shift)
            );
        }
        Err(NamespaceError::TooManyLogicalBlocks {
            unit_size_bytes,
            logical_blocks,
        }) => {
            assert!(unit % (1 << shift) == 0 && unit >> shift > u64::from(u16::MAX));
            assert_eq!((unit_size_bytes, logical_blocks), (unit, unit >> shift));
        }
        Err(_) => panic!("blocks_per_transfer refuses with no other error"),
    }
}
