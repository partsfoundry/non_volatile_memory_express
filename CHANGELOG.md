# Changelog

Dates are UTC. One line per release, what changed and why, so a reader of the diff has the
sentence beside it.

## 0.1.0-pre.10

- Breaking: `memory_address_kinds` is pinned by its release tag `v0.1.0-pre.1` in place of a commit.
  A caller that pins it by `rev` must name the same `tag`, because Cargo reads the two as different
  sources and the address types do not match.

## 0.1.0-pre.9

- Breaking: every address the controller reads is a `VirtualDeviceAddress` of `memory_address_kinds`, in place of `u64`. That covers the two entries of `PhysicalRegionPagePair`, the entries `physical_region_page_list` writes and the address fields of `PhysicalRegionPageError`. It also covers the address parameters of both pointer builders, `Command::identify`, the two queue builders and `Namespace::transfer_command`. A processor or physical address passed in its place no longer compiles. The encoded commands and the `Display` text of the errors do not change. The `Debug` text of an address names its type and prints hexadecimal.

## 0.1.0-pre.8

- Breaking: every accessor, field, variant field and parameter that counts bytes puts a quantity word before `_bytes`. `PageSize::bytes` is `size_bytes`, and the `bytes` field of `PageSizeError::NotPowerOfTwo` and `OutOfRange` is `size_bytes`. `unit_bytes` is `unit_size_bytes`, `logical_block_bytes` is `logical_block_size_bytes` and `metadata_bytes` is `metadata_size_bytes`, in the error variants too. `IdentifyController::maximum_data_transfer_bytes` is `maximum_data_transfer_size_bytes`. The `qemu_driver.page_bytes` example option is `qemu_driver.page_size_bytes`. The reader sees which kind of count a name holds without opening its type.

## 0.1.0-pre.7

- Breaking: names ruled 2026-12-03. The word is `id` everywhere in a name, also inside an expanded
  acronym: `CommandIdentifierSet` is `CommandIdSet` and `FEATURE_IDENTIFIER_NUMBER_OF_QUEUES` is
  `FEATURE_ID_NUMBER_OF_QUEUES`. The private modules `command_identifier_set` and `identifiers` are
  `command_id_set` and `ids`. The names of the Identify command and its structures keep the verb.

## 0.1.0-pre.6

- Breaking: `parse_identify_namespace` and `parse_identify_controller` return
  `Result<_, IdentifyError>`, and `IdentifyNamespace::blocks_per_transfer`, `Namespace::new` and
  `Namespace::from_identify` return `Result<_, NamespaceError>`, in place of `Option`. Each
  variant names one cause and carries the values it refused, so a caller can tell a short
  structure from an unsupported format, and a zero unit from one too large to count.
- Breaking: `enabled_controller_configuration`, `physical_region_page_pair`,
  `physical_region_page_list` and `Namespace` take one `PageSize` type. `PageSize::new` builds it
  for a power of two from 4 KiB to 128 MiB, so the size written to the controller and the size
  the pointers use cannot drift apart. The pointer builders return
  `Result<_, PhysicalRegionPageError>` in place of `Option` and no longer panic on a page size.
- Breaking: `Command` and `Capabilities` keep their fields private. `Command::as_dwords` reads the
  entry, and `Capabilities::new` and `Capabilities::raw` build and read the register, so a later
  release can check either without breaking callers.
- Breaking: `SubmissionQueue`, `CompletionQueue` and `CommandIdentifierSet` no longer derive
  `Clone` or `Copy`. A copy of a ring or of the identifiers in flight would let two owners hand
  out the same slot or identifier.
- Breaking: `CommandId` and `IoQueueId` replace the bare `u16` command and queue identifiers in
  every builder, `CommandIdentifierSet` and `Completion::command_id`. `IoQueueId::new` refuses 0,
  the admin pair, with `AdminQueueIdError`.
- Breaking: `Capabilities::doorbell` replaces the free `doorbell` function and reads the doorbell
  stride from the register itself, so a caller cannot pass the wrong field.
- Breaking: `Namespace::transfer_command` takes the command identifier as a `CommandId`, uses the
  namespace's own page size, and returns `Result<_, TransferCommandError>` in place of `Option`.
- Breaking: `logical_block_size_shift` and `metadata_size_bytes` are removed. They existed only to
  recover what the parse refused, and `IdentifyError` now carries it.
- New: `Command::delete_io_submission_queue` and `Command::delete_io_completion_queue`, with their
  opcodes, so a driver can tear down an I/O queue pair and create it again in fresh memory. A
  successful submission queue deletion completes every command still in that queue (section 5.6).
- New: `Command::set_number_of_queues`, with `ADMIN_SET_FEATURES` and
  `FEATURE_IDENTIFIER_NUMBER_OF_QUEUES`, so a driver can ask for its I/O queues before it creates
  them.
- New: `Command::to_le_bytes` and `Completion::from_le_bytes`, the entries' bytes in wire order on
  any host. The page list builder states the byte order the controller reads.
- New: `CompletionQueue::pop_if_owned`, which pops only an entry the driver owns, so a stale entry
  cannot cost a caller its place in the phase.
- New: `CLASS_CODE`, the class code every controller this crate drives reports on Peripheral
  Component Interconnect (PCI). It moved here from `pci_configuration_space`, which no longer
  names the classes of particular controllers. The name is provisional until the first release.
- `push`, `pop`, `acquire`, every `Command` builder and the decoders carry `#[must_use]`, and the
  value types and the two errors derive `Hash`. The crate forbids `unsafe` code.
- `record_head` and `release` document their errors under `# Errors`, and `Command::read` and
  `write` their panic under `# Panics`. `Capabilities`, the `Command` builders,
  `Completion::from_dwords` and `parse_identify_namespace` carry examples.
- The package includes `docs/`, which the README names, and the manifest names the
  documentation's address.

## 0.1.0-pre.5

- `parse_identify_namespace` refuses a namespace whose logical block address (LBA) format in use carries metadata, which the
  crate does not support. It accepted one as if each block held only its data, so a caller sized
  transfer buffers too small. New: `metadata_size_bytes` reports the metadata size a refusal saw.
- The format index is `FLBAS` bits 3:0 with bits 6:5 above them, so for a namespace formatted
  with format 16 or above the crate reads that format's entry, not another's. The upper bits
  count only when the namespace supports more than 16 formats, as the specification says. The
  parse refuses an index past `NLBAF`, and `logical_block_size_shift` and `metadata_size_bytes`
  return `None` for it.

## 0.1.0-pre.4

- The crate's code does not change. The QEMU driver example runs at queue depth 2 and with a 16 KiB
  page, and checks every reported head.
- The README states under BUGS that the crate does not support completion by interrupt yet and does
  not read the queue entry sizes that Identify Controller reports.

## 0.1.0-pre.3

- Names follow the architect's rulings, with no alias for the old spellings. `InFlight` is
  `CommandIdentifierSet`, and its `mint` is `acquire`. `Completion::command_retry_delay` is
  `command_retry_delay_selector`, `is_more_set` is `has_more_status_information`, and
  `is_do_not_retry_set` is `is_retry_refused`.
- `IdentifyController::maximum_data_transfer_size_shift` is `maximum_data_transfer_page_shift`,
  a count of pages of the controller's minimum page size. `IdentifyNamespace::blocks` is
  `size_in_logical_blocks`, and `shutdown_controller_configuration` is
  `controller_configuration_with_shutdown_notification`.
- The specification mnemonics stay as documentation aliases.

## 0.1.0-pre.2

- Each decoded field has its specification mnemonic as an alias, and the transfer unit travels
  with `Namespace`. The memory page size is an argument of the enabling configuration, and
  `maximum_data_transfer_size_shift` ends in its unit.
- New: Identify Controller parsing, and the completion status read by its parts. The phase
  readers take their names from the question each answers.
- New: an Admin Queue Attributes builder, the clean shutdown value and Shutdown Status bits, and
  command identifiers tracked in flight.
- New: the page list a transfer of three or more pages needs.
- A software controller example runs the whole loop.

## 0.1.0-pre.1

- First version.

## BUGS

- The template's lag check guards the CI pin, not this file; a change that matters to a user of
  the crate belongs in a release line here.
