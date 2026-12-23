# What the harnesses prove

Nineteen Kani harnesses in the `verification` module prove the properties below. A physical region
page (PRP) entry is a page address in a transfer's data list, and a logical block address (LBA)
numbers the fixed-size blocks of a namespace.

- `submission_push_stays_in_bounds`: a push onto any ring returns a slot inside the ring and leaves
  a legal tail, or returns `None` and changes nothing, and it returns `None` exactly when the ring
  is full.
- `completion_pop_stays_in_bounds_and_flips_only_at_the_wrap`: a completion pop keeps the head
  inside the ring, and the expected phase flips exactly once per lap.
- `distinct_doorbells_never_collide`: two different (queue, role) pairs never share a doorbell
  offset under `Capabilities::doorbell`, for every capabilities register a controller may report.
- `physical_region_page_pair_is_total_and_page_disciplined`: for any base, length and page size
  from 4 KiB to 64 KiB, the pair either refuses or covers the transfer; the second entry is zero when one page suffices,
  and otherwise the page boundary right after the base.
- `a_page_list_names_exactly_the_pages_after_the_first`: for page sizes from 4 KiB to 16 KiB, a
  PRP list built for a transfer of three or more pages names each page after the first, page-aligned and in order. It ends at the page
  that holds the transfer's last byte, writes no slot past them and stays inside the list's own
  page. A refused list, and the list of a one- or two-page transfer, stay unchanged.
- `a_transfer_command_is_only_built_for_a_block_the_namespace_has`: `Namespace::transfer_command`
  builds a command only for a block whose last byte lies inside the namespace, and never overflows
  computing its LBA, for any block number, buffer address and namespace size.
- `a_transfer_command_names_only_logical_blocks_the_namespace_has`: the starting logical block
  and the count an accepted transfer command carries end inside the namespace, for a 4096-byte
  unit over 512-byte to 4096-byte logical blocks, so the unit and the count cannot disagree.
- `identify_parse_is_total_and_bounds_the_shift`: no controller response panics the Identify
  namespace parse, and every accepted LBA shift lies between 9 and 12, so a 4 KiB transfer covers
  1 to 8 logical blocks.
- `identify_parse_accepts_exactly_the_formats_without_metadata`: for any device response, a
  namespace parse accepts exactly when the format in use is among the listed formats, has a block
  size from 512 to 4096 bytes and carries no metadata. The upper format index bits count only when the namespace
  declares more than 16 formats.
- `identify_controller_parse_is_total_and_reads_its_bytes`: no controller response panics the
  Identify Controller parse. The parse accepts every answer of 520 bytes or more, reading the transfer
  limit from byte 77 and the namespace count from bytes 516 to 519. The limit in bytes is the
  minimum page shifted by that shift, or `u64::MAX` when there is none or it does not fit.
- `capabilities_decode_is_total_and_reads_the_specified_bits`: for any value of the capabilities
  register, every `Capabilities` field lies in the range its width allows and equals the bits at
  its place in the register.
- `controller_configuration_round_trips_the_page_size`: `PageSize::new` accepts exactly the
  powers of two from 4 KiB to 128 MiB, and `enabled_controller_configuration` encodes each so that
  its Memory Page Size field decodes back to the same size. `PageSize::new` accepts every minimum
  and maximum a capabilities register can name.
- `admin_queue_attributes_round_trip_the_two_sizes`: for any two counts from 2 to 4096,
  `admin_queue_attributes` packs each 0-based into its own 12-bit field, so both decode back to
  the counts asked for, and it sets no reserved bit.
- `a_shutdown_notification_changes_only_its_field`: for any configuration word,
  `controller_configuration_with_shutdown_notification` leaves the Shutdown Notification field at the normal value
  01b, whatever it held, and keeps every other bit; the two Shutdown Status bits sit at bits 2:3.
- `completion_decode_is_total_and_rebuilds_double_word_three`: for any four dwords, the command
  identifier, the phase tag and the 15-bit status field rebuild dword 3 exactly, so the decode
  loses no bit, doubles none and reads none from the wrong place.
- `completion_status_parts_rebuild_the_status_field`: for any dword 3, the status code, the code
  type, the retry delay, More and Do Not Retry each lie in the range their width allows. Together
  they rebuild the 15-bit status field. Success is exactly an all-zero field, and the phase read
  from dword 3 alone equals the decoded phase tag.
- `no_command_identifier_releases_twice`: for any set of identifiers in flight, `CommandIdSet::release`
  frees an identifier exactly when it is in flight, so the set refuses a second completion for it.
  `CommandIdSet::acquire` hands out only a free identifier and refuses only when the set is full.
- `record_head_accepts_only_a_head_the_controller_can_have_reached`: for any ring state and any
  head a controller reports, `SubmissionQueue::record_head` records the head only when it lies from
  the recorded head forward, round the ring, to the tail. Any other head returns
  `ImpossibleHeadError` with the ring unchanged, and no reported head panics the driver.
- `blocks_per_transfer_never_truncates_the_count`: for any transfer unit and any accepted LBA
  shift, `IdentifyNamespace::blocks_per_transfer` returns a count of at least 1 that covers exactly
  the unit, or a `NamespaceError`. A unit of 65536 logical blocks or more never wraps to a count of
  0.
