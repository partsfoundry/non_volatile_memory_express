# The stranger cadence

The release's whole claim is that a stranger, given this repository and nothing else, can build
the crate and run its proofs from the README alone. An agent with no prior knowledge of the project runs that check on a
cadence, and the weekly `stranger cadence` job fails when the
last run is past 28 days.

What a run is:

1. Start from nothing: a fresh agent with no memory, instructions or other context about the project,
   on a clean stock Ubuntu host, cloning the repository from GitHub. It reads only what a stranger
   finds: this repository, the pages it links to, its public issues, crates.io and docs.rs.
2. Follow the README and nothing else: build, test, and run the proofs.
   The README must name the build and test commands (with any feature a test target needs), the
   bare-metal build with `rustup target add`, the Kani install before the first `cargo kani`, how
   long the proofs take and how to run one harness, what a passing run prints that looks alarming,
   how to run and revert one falsification patch, and how to check the minimum Rust version.
   Each one it lacks is a finding.
3. Note every place the README lied, omitted, or assumed. Those are findings against the README,
   not against the stranger.
4. Commit the agent's report unchanged as `docs/stranger-test-runs/YYYY-MM-DD.md`, record its date
   on the line below, and add a paragraph after that line that begins `Result of that run:`, states
   the outcome in a sentence and links the report. Each finding becomes an issue only when it
   gives a wrong result, is a security matter or blocks other work, and otherwise goes on the
   repository's cleanup issue, the one open issue titled `Cleanup: small findings` (open it if
   there is none). Report a vulnerability privately, as `SECURITY.md` says, never in a public
   issue; when the report describes one, record the date now, and commit and link the report only
   after a release carries the fix, or after the default branch does when the crate has no release.
   Link each public issue from that paragraph. The report sits in its own folder because
   the prose gates read `docs/*.md` only, and the vocabulary, spelling, service-model and link
   checks of `check / standalone` skip a report of that name there; a report kept unchanged is not
   written to pass them.

Last run: 2026-12-23

Result of that run: the stranger built the crate, passed 77 unit tests, 1 example test, 32
documentation tests and 1 compile-fail test, verified all 19 Kani harnesses, applied and reverted
all 19 falsification patches, fuzzed all three targets, checked the minimum Rust version and the
bare-metal build, and passed the QEMU run, after installing a C toolchain the README did not name
then. The report is [docs/stranger-test-runs/2026-12-23.md](stranger-test-runs/2026-12-23.md).
#82 and #102 fix the README and QEMU instruction gaps it found, tracked by #85 to #95; the
comparison finding is #80, and the small findings are on #84.

## The QEMU run

`examples/qemu_driver.rs` is the README loop against QEMU's emulated `NVMe` controller. A static
build of it is the whole initial file system of a Linux guest, so no kernel driver ever binds the
controller, and the guest has no I/O memory management unit, so the physical address of a page is
its device address. The disk is a scratch image file, the run touches no real drive, and the example
refuses any controller that is not QEMU's. On Ubuntu 24.04, install the host packages with
`sudo apt-get install qemu-system-x86 qemu-utils cpio build-essential`. This repository's
`.gitignore` lists `/run/` and `/vmlinuz`, so the run artifacts do not show in `git status`.

Build the example statically, and make a one-file initial file system of it:

```sh
RUSTFLAGS="-C target-feature=+crt-static" \
  cargo build --release --example qemu_driver --target x86_64-unknown-linux-gnu
mkdir -p run/root
cp target/x86_64-unknown-linux-gnu/release/examples/qemu_driver run/root/init
(cd run/root && echo init | cpio -o -H newc > ../initramfs.cpio)
```

Make a 64 MiB scratch disk whose block 0 starts with the marker the example checks:

```sh
qemu-img create -f raw run/disk.img 64M
printf 'non_volatile_memory_express QEMU run, block 0\n' | dd of=run/disk.img conv=notrunc
```

Any x86-64 Linux kernel with the Peripheral Component Interconnect (PCI) bus, the 8250 serial
console and `devtmpfs` built in will do. For example, Ubuntu's
`linux-image-unsigned-7.0.0-56-generic` package has one. Fetch it, unpack it into the ignored
`run/` directory, and copy its `boot/vmlinuz-7.0.0-56-generic` to `vmlinuz`:

```sh
(cd run && apt-get download linux-image-unsigned-7.0.0-56-generic)
mkdir -p run/kernel
dpkg-deb -x run/linux-image-unsigned-7.0.0-56-generic_*.deb run/kernel
cp run/kernel/boot/vmlinuz-7.0.0-56-generic vmlinuz
```

The last run used that package. Boot it, bounded:

```sh
timeout 120 qemu-system-x86_64 -machine q35 -m 512 -nographic -no-reboot \
  -kernel vmlinuz -initrd run/initramfs.cpio -append "console=ttyS0 panic=-1 quiet" \
  -drive file=run/disk.img,if=none,id=disk,format=raw -device nvme,serial=scratch,drive=disk
dd if=run/disk.img bs=4096 skip=1 count=1 | head -1
```

Add `-accel kvm -cpu host` where the host allows it. Two more words on the `-append` line shape
the run: `qemu_driver.depth=2` makes both ring pairs two entries deep, so every ring wraps within
the run, and `qemu_driver.page_size_bytes=16384` configures the controller for a 16 KiB memory page,
which the example takes from a 2 MiB huge page because it needs physically contiguous memory.
The kernel needs `CONFIG_HUGETLBFS` for the second. The last run, QEMU 10.2.1 with an Ubuntu 7.0
kernel and no accelerator, printed this with both words:

```text
qemu_driver: /sys/bus/pci/devices/0000:00:03.0, CAP 0x004008200f0107ff
qemu_driver: enabled, CC 0x00460101, 16384-byte pages, rings of 2
qemu_driver: namespace identifiers up to 256, transfers up to 524288 bytes
qemu_driver: namespace 1, 131072 blocks of 512 bytes
qemu_driver: read block 0, the marker is there
qemu_driver: wrote block 1, flushed, read it back unchanged
qemu_driver: admin ring pair, 4 commands, 2 laps, every head the tail: 1 0 1 0
qemu_driver: I/O ring pair, 8 commands, 4 laps, every head the tail: 1 0 1 0 1 0 1 0
qemu_driver: shutdown complete
qemu_driver: PASS
```

and powered the guest off. Every submission queue head the controller reported was the tail the
example had just written, across every wrap of both rings. The `dd` line printed
`written by the qemu_driver example, block 1`. The same run passed with neither word (rings of 64,
4 KiB pages, 128 I/O commands over two laps), with each word alone, and with
`logical_block_size=4096,physical_block_size=4096` on the device (16384 blocks of 4096 bytes). On a
blank image it stopped at the read of block 0 with `FAIL`, as it should, and `qemu_driver.depth=1`
stopped before touching the controller.
