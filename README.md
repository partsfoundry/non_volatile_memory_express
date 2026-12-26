# `non_volatile_memory_express`

[![check](https://github.com/partsfoundry/non_volatile_memory_express/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/partsfoundry/non_volatile_memory_express/actions/workflows/ci.yml?query=branch%3Amain)
[![proofs](https://github.com/partsfoundry/non_volatile_memory_express/actions/workflows/proofs.yml/badge.svg?branch=main)](https://github.com/partsfoundry/non_volatile_memory_express/actions/workflows/proofs.yml?query=branch%3Amain)
[![license](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](https://github.com/partsfoundry/non_volatile_memory_express#license)
[![minimum Rust version](https://img.shields.io/badge/rust-1.85%2B-blue.svg)](https://github.com/partsfoundry/non_volatile_memory_express/blob/main/Cargo.toml)

The queue mechanics of an `NVMe` (Non-Volatile Memory Express) driver, as pure logic. It covers
register field decode, command building, submission and completion ring arithmetic with the phase
tag, doorbell addressing, Physical Region Page (PRP) construction and Identify namespace and
controller parsing.
A logical block address (LBA) numbers the fixed-size blocks of a namespace, counting from 0.
It follows revision 1.4 of the `NVMe` base specification, with one exception. The upper format
index bits of Formatted LBA Size (`FLBAS`) and the Number of Unique Attribute LBA Formats
(`NULBAF`) field come from the Non-Volatile Memory (NVM) Command Set Specification 1.1 (section
5.5 and figures 114 and 176). Every other section number in this crate's documentation is
revision 1.4's. The crate is `no_std`, needs no allocator and performs no I/O.
You supply the volatile memory-mapped input/output (MMIO) accessors, the direct memory access (DMA)
memory and the timing (reset, enable, timeouts). The crate computes every value you write and
checks every value the controller hands back.

A PRP entry is the address of one page of a transfer's data, as the controller sees it.
`VirtualDeviceAddress`, from the `memory_address_kinds` crate, is its type. Behind an input-output
memory management unit (IOMMU) it is the address that unit translates. Without one it is the
physical address, plus any offset the host bridge applies (`dma-ranges` in a device tree). A command
carries two of them, PRP1 and PRP2. A longer transfer points PRP2 at a list of more entries, which
`physical_region_page_list` builds. A block is the unit of storage a controller exposes. A transfer
unit is the number of bytes one transfer command carries.

## EXAMPLES

To build and test, install Rust 1.85 or newer (for example with `rustup`:
`curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`, then `rustup default stable`).
Install a C compiler and linker too (on Ubuntu, the `build-essential` package). Then run
`cargo build` and `cargo test` from the crate's directory. The test run also compiles the example
below as a documentation test.

The crate is not yet published (`publish = false` in `Cargo.toml`). Depend on it, and on the
address type it takes, by Git:

```sh
cargo add --git https://github.com/partsfoundry/non_volatile_memory_express non_volatile_memory_express
cargo add --git https://github.com/partsfoundry/memory_address_kinds --tag v0.1.0-pre.1 memory_address_kinds
```

The second command names the exact release tag in this crate's `Cargo.toml`, because the crate
does not re-export the type and another tag, or a `rev` of the same commit, is another type to
the compiler. The first command also accepts `--tag <tag>` to select a pre-release tag. With one,
give the second command the `tag` or `rev` that the `Cargo.toml` of that release names. Read the
documentation with `cargo doc --open`; `docs.rs` has no page until publish.

```rust
use memory_address_kinds::VirtualDeviceAddress;
use non_volatile_memory_express::{
    Capabilities, Command, CommandId, Completion, CompletionQueue, Doorbell, PageSize,
    SubmissionQueue, admin_queue_attributes, physical_region_page_pair,
};

fn main() -> Result<(), Box<dyn core::error::Error>> {
// The controller's Capabilities register, read from offset 0 of BAR0. This one reports a Doorbell
// Stride of 0.
let capabilities = Capabilities::new(0x0040_0000_0f00_07ff);
// The memory page size the controller is enabled with, which every pointer builder takes too.
let page_size = PageSize::new(4096)?;

// Bring-up writes the admin ring sizes to the Admin Queue Attributes register before it enables
// the controller; the driver's own admin rings use the same counts.
assert_eq!(admin_queue_attributes(32, 32), 0x001f_001f);

let mut submission_queue = SubmissionQueue::new(64);
let mut completion_queue = CompletionQueue::new(64);

// Read eight 512-byte blocks from LBA 0 of namespace 1 into a buffer that straddles a page.
let buffer = VirtualDeviceAddress::new(0x4000_0800);
let pages = physical_region_page_pair(buffer, 4096, page_size)?;
// Command identifier 1, namespace 1, starting logical block 0, eight blocks.
let command_id = CommandId::new(1);
let read = Command::read(command_id, 1, 0, 8, pages);
// Write `read.to_le_bytes()` into submission slot `slot`, issue a write barrier, then ring the
// tail:
let slot = submission_queue.push().ok_or("the ring is full")?;
assert_eq!(capabilities.doorbell(1, Doorbell::SubmissionTail), 0x1008); // write the tail here
assert_eq!((slot, submission_queue.tail()), (0, 1));
assert_eq!(read.as_dwords()[1], 1);

// Poll dword 3 of completion slot `completion_queue.head()` until its phase bit (bit 16) carries
// the expected phase, issue a read barrier, then read dwords 0 to 2. Here the controller reports
// submission queue head 1 (it consumed the command in slot 0) for submission queue 1, and echoes
// command identifier 1 with status 0.
let double_word_three = 1 | (1 << 16);
assert_eq!(Completion::is_phase_tag_set(double_word_three), completion_queue.expects_phase_tag_set());
let done = Completion::from_dwords([0, 0, 1 | (1 << 16), double_word_three]);
assert!(completion_queue.is_owned(&done)); // the phase tag only
// Ownership says the entry is fresh, not that it answers a command this driver issued: match the
// identifiers against the commands in flight.
assert!(done.submission_queue_id == 1 && done.command_id == command_id && done.is_success());
// The head comes from the controller, so it is checked: an impossible one is an error to handle
// (here, by returning it), never a panic.
submission_queue.record_head(done.submission_queue_head)?;
// Write the new head to `capabilities.doorbell(1, Doorbell::CompletionHead)`.
assert_eq!(completion_queue.pop(), 1);
Ok(())
}
```

`examples/software_controller.rs` runs the whole loop against a controller modeled over two
`Vec`s: it drives both rings through three laps, checks each identifier with `CommandIdSet` and each
reported head, and refuses one impossible head at the end. `cargo test` runs it, and
`cargo run --example software_controller` prints the heads. Copy its `SoftwareController` as a test
double.

`examples/qemu_driver.rs` runs the same loop against QEMU's emulated `NVMe` controller, from Linux
user space: bring-up, Identify, one I/O queue pair, a read, a write, a flush and a clean shutdown.
It refuses any controller but QEMU's. `docs/stranger-test.md` gives the commands that build it,
boot it under `qemu-system-x86_64` and check the disk image afterwards.

## What is proven

To run the proofs, install Kani as its
[installation guide](https://model-checking.github.io/kani/install-guide.html) says:
`cargo install --locked kani-verifier --version 0.68.0`, then `cargo kani setup` once (it
downloads a pinned nightly toolchain). Run `cargo kani` from the crate's directory. The harnesses
pass on Kani 0.68.0; all nineteen take about 75 seconds of proof work, 125 seconds wall time in the
last run on a shared 80-logical-processor host, compile included, after the setup. To run one, add
`--harness <name>`. The harnesses are `submission_push_stays_in_bounds`,
`completion_pop_stays_in_bounds_and_flips_only_at_the_wrap`, `distinct_doorbells_never_collide`,
`physical_region_page_pair_is_total_and_page_disciplined`,
`a_page_list_names_exactly_the_pages_after_the_first`,
`a_transfer_command_is_only_built_for_a_block_the_namespace_has`,
`a_transfer_command_names_only_logical_blocks_the_namespace_has`,
`identify_parse_is_total_and_bounds_the_shift`,
`identify_parse_accepts_exactly_the_formats_without_metadata`,
`identify_controller_parse_is_total_and_reads_its_bytes`,
`capabilities_decode_is_total_and_reads_the_specified_bits`,
`controller_configuration_round_trips_the_page_size`,
`admin_queue_attributes_round_trip_the_two_sizes`,
`a_shutdown_notification_changes_only_its_field`,
`completion_decode_is_total_and_rebuilds_double_word_three`,
`completion_status_parts_rebuild_the_status_field`, `no_command_identifier_releases_twice`,
`record_head_accepts_only_a_head_the_controller_can_have_reached` and
`blocks_per_transfer_never_truncates_the_count`. Each property they prove is in
[`docs/what-is-proven.md`](https://github.com/partsfoundry/non_volatile_memory_express/blob/main/docs/what-is-proven.md).

Each harness has a falsification record at `falsifications/<module.path>.<harness>.patch`.
Apply one with `patch --no-backup-if-mismatch -p1 < falsifications/<module.path>.<harness>.patch`
from the crate root, then run `cargo kani --harness <harness>`. The patch makes that harness fail;
its header names the assertion it expects to break, and a failing check names it. Kani may also
report a placeholder for a formatted assertion message, a failure such as `index out of bounds`, an
overflow check, or a second assertion beside the named one. Undo the patch with
`patch --no-backup-if-mismatch -R -p1 < <the same patch>`. The flag keeps `patch` from writing
`.orig` backup files. The failure shows that the proof checks something.

## Fuzzing

Three cargo-fuzz targets in `fuzz/` feed the decoders arbitrary controller bytes. `identify_namespace`
reads the Identify namespace structure and builds a transfer from it, for a 4096-byte unit and for
a unit of any size. `completion` decodes completion queue entries, drives a completion ring with
them and records each entry's submission queue head. `capabilities` decodes the `CAP` register and
derives doorbell offsets and page pointers from it. Install the nightly toolchain with
`rustup toolchain install nightly`, then the runner once with `cargo install cargo-fuzz`. Run one
target with `cargo +nightly fuzz run <target>`, bounded with `-- -max_total_time=<seconds>`; the
weekly fuzz job runs all three for a bounded time.

## Memory ordering

The crate performs no memory access, so the caller owns the ordering both rings need, and on a
weakly ordered host (Arm, RISC-V) it needs barriers. On the submission side, issue a write barrier
between the stores of the 64-byte entry and the write of the tail doorbell, or the controller may
fetch a stale entry. On the completion side, read dword 3 of the entry first and test its phase bit
(bit 16) against the phase `CompletionQueue::is_owned` expects. Once it matches, issue a read
barrier, then read dwords 0 to 2, and decode all four with `Completion::from_dwords`. Reading all
four dwords before the phase test lets the loads of dwords 0 to 2 run ahead of the controller's
write while dword 3 follows it, and the fresh phase then carries a stale head and command
identifier.

## Bring-up and shutdown

The crate computes the register values, and the caller writes them in the order the
specification sets (section 7.6.1 for bring-up, section 7.6.2 for shutdown). The offsets are in the
`registers` module. This is a reduced list. It leaves out these steps, which a general driver also
performs:

- Before step 1, the Peripheral Component Interconnect (PCI) command-register setup (Memory Space
  Enable and Bus Master Enable; section 7.6.1 step 1).
- Before the first I/O queue is created, the Set Features command with Number of Queues, which
  `Command::set_number_of_queues` builds (section 7.6.1 step 8).
- After that command, the interrupt registers (section 7.6.1 step 8), and at any point once the
  controller is ready, the asynchronous event setup (section 7.6.1 step 11). The crate builds
  neither.
- Before step 5, the end of I/O (section 7.6.2 steps 1 to 3). The driver stops submitting I/O
  commands and lets the outstanding ones complete. It then deletes every I/O submission queue with
  `Command::delete_io_submission_queue`, and after them every I/O completion queue with
  `Command::delete_io_completion_queue`.

1. Clear the enable bit (write 0 to Controller Configuration), then wait for Controller Status to
   clear `CONTROLLER_STATUS_READY`, for at most `Capabilities::timeout_in_500_millisecond_units`
   times 500 milliseconds.
2. Write `admin_queue_attributes` to the Admin Queue Attributes register, then the device
   addresses of the admin submission and completion rings to their two base address registers.
3. Write `enabled_controller_configuration` for a page size between
   `Capabilities::minimum_page_size_bytes` and `Capabilities::maximum_page_size_bytes`, then wait
   for `CONTROLLER_STATUS_READY`, giving up on `CONTROLLER_STATUS_FATAL`.
4. Identify the controller and the namespace with `Command::identify`, then create each I/O
   completion queue before the submission queue that completes into it.
5. To shut down, write `controller_configuration_with_shutdown_notification` of the value written in step 3, and
   wait for `CONTROLLER_STATUS_SHUTDOWN_COMPLETE` before removing power. Do not give up before the
   Runtime D3 entry latency has passed, or before one second when the controller reports 0
   (section 7.6.2). The latency is a count of microseconds in bytes 88 to 91 of the Identify
   Controller data, little-endian. `parse_identify_controller` does not read it, so the driver does.
   `Capabilities::timeout_in_500_millisecond_units` bounds only the waits on
   `CONTROLLER_STATUS_READY`.

`examples/qemu_driver.rs` follows this reduced list against QEMU's emulated controller. It also
sets the PCI command register before step 1. It creates its I/O queues without the Set Features
command and shuts down without deleting them. It gives up on the shutdown after a fixed ten seconds
and does not read the latency.

## BUGS

- `SubmissionQueue` models one ring and keeps no count of commands in flight. `push` returns
  `None` when the ring is full. The caller decides whether that is a bug or a reason to wait.
- `CompletionQueue::is_owned` tests the phase tag and nothing else. A controller that writes an
  entry with a fresh phase and a command identifier nobody issued passes it, so the caller matches
  `command_id` and `submission_queue_id` against the commands it has in flight.
- The queue builders `Command::create_io_completion_queue` and
  `Command::create_io_submission_queue` panic on fewer than two entries. This is a caller
  mistake, and no value the controller writes reaches the panic. The caller checks the queue depth
  against `Capabilities::maximum_queue_entries`. Queue identifier 0, the admin pair, cannot reach
  the I/O queue builders, since `IoQueueId::new` refuses it.
- `physical_region_page_pair` covers at most two pages and refuses a longer transfer with
  `PhysicalRegionPageError::NeedsList`. `physical_region_page_list` builds the list for one, in a
  page the caller maps, and refuses a list that would cross into a second list page with
  `PhysicalRegionPageError::ListCrossesPage`: a 4 KiB page carries a transfer of up to 513 pages.
- `parse_identify_controller` reads `MDTS` and `NN` and leaves the queue entry sizes, `SQES` and
  `CQES` (bytes 512 and 513), unread. `enabled_controller_configuration` always configures
  64-byte submission and 16-byte completion entries, the sizes of the non-volatile memory (NVM) command set, which the
  command builders and both rings assume and which Linux also writes unconditionally. A driver for
  a controller that reports other sizes reads those two bytes itself.
  `parse_identify_controller` also leaves the Runtime D3 entry latency (bytes 88 to 91) unread;
  step 5 of "Bring-up and shutdown" says how to use it.
- Completion by interrupt is not supported yet. `Command::create_io_completion_queue` writes
  `IEN`=0 and interrupt vector 0, the builders take no vector, and `registers` names neither
  `INTMS` nor `INTMC`, so a driver polls the phase tag. Prior art for adding it:
  [tgoskits](https://github.com/rcore-os/tgoskits) `drivers/blk/nvme-driver` (MIT). It uses extended
  message signaled interrupts, with vector 0 for the admin queue and a vector of its own for each
  I/O queue pair. With fewer than two vectors it falls back to one queue on the legacy interrupt
  pin, masked through `INTMS` and
  unmasked through `INTMC`.
- `parse_identify_namespace` refuses LBA formats outside 512 bytes to 4 KiB per block, any
  format index past `NLBAF`, and any format with metadata, at the end of each block or in a
  separate buffer. The read and write
  builders carry no Metadata Pointer. Each refusal is an `IdentifyError` variant that carries what
  it refused: the structure's length, the format index, the block size or the metadata size.
- Not proven: the meaning of a status code within its code type, and anything in time, which
  belongs to the caller. The proofs place each part of the status field at its bits, and the crate
  names only the generic code type and two of its codes.

The public structs that a later release may widen (`Completion`, `IdentifyController`,
`IdentifyNamespace` and `Namespace`) are `#[non_exhaustive]`. Build a `Namespace` from the Identify
answer with `Namespace::from_identify`, or with `Namespace::new` when there is no answer to read,
and read the other three from the controller's answers. Before Identify has answered, a driver holds
`Option<IdentifyNamespace>`; no placeholder value of the type stands for a namespace nobody has
read.

## How it differs from Linux and the Rust drivers

The Linux driver (`drivers/nvme/host`, read at v7.4) owns the whole data path: a tag set per queue, PRP lists and
scatter-gather lists, many queue pairs, interrupts, reset, timeouts, shutdown and the admin command
set. The polled user-space driver of the Storage Performance Development Kit (SPDK), read at version 26.09, does
the same outside the kernel. Rust driver crates such as `nvme-driver` 0.8.2 own their direct memory
access and issue the commands themselves, and Redox `nvmed` (read at commit `63f882cb4d6d` of the
Redox base repository) is a driver service of its own. This crate is none
of those. It builds one command at a time and walks one ring pair, as pure logic with no I/O, no
allocator and no `unsafe`. Its one dependency is the address type. So it compiles for any target
and the model checker reaches all of it. It checks what the controller hands back instead of
trusting it: a submission queue head the controller cannot have reached is an error, not a recorded
value. So is a completion for a command identifier `CommandIdSet` does not hold, which stands in
for the tag set.

What that costs you: you write the volatile register accessors, the direct memory access
allocation, the admin bring-up sequence and every wait, and you acquire and release each command
identifier yourself, on push and on its completion. A PRP list reaches as far as one list page,
since the crate does not chain list pages. The crate gives the shutdown values
(`controller_configuration_with_shutdown_notification` and the two `CONTROLLER_STATUS_SHUTDOWN_*` bits), and the
driver writes the one and waits for the other before it removes power.

Each claim above describes the version it names.
[`docs/compared-crates.toml`](https://github.com/partsfoundry/non_volatile_memory_express/blob/main/docs/compared-crates.toml)
records the date of each reading; a weekly check opens an issue when one of these drivers releases a
newer version or its source changes.

## Minimum Rust version

Rust 1.85, the `rust-version` in `Cargo.toml`. To check it, run
`rustup toolchain install 1.85 --profile minimal`, then `cargo +1.85 test`. For the bare-metal
build, add the target with `rustup target add --toolchain 1.85 aarch64-unknown-none-softfloat` and
run `cargo +1.85 build --target aarch64-unknown-none-softfloat`.

## License

Licensed under either of MIT
([LICENSE-MIT](https://github.com/partsfoundry/non_volatile_memory_express/blob/main/LICENSE-MIT)) or
Apache-2.0
([LICENSE-APACHE](https://github.com/partsfoundry/non_volatile_memory_express/blob/main/LICENSE-APACHE)),
at your option.
