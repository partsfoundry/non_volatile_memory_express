//! **The decoded Controller Capabilities register**: the fields of `CAP` that queue setup and
//! bring-up read.

use crate::doorbell::Doorbell;
use crate::registers;

/// The Controller Capabilities register (`CAP`, section 3.1.1), with a method for each field that
/// queue setup and bring-up read. A newtype over the raw 64-bit value, read from offset 0 of Base
/// Address Register 0 (BAR0), so the bit positions live in exactly one place.
///
/// # Examples
///
/// ```
/// use non_volatile_memory_express::Capabilities;
///
/// // A controller that allows 2048-entry queues, 4-byte doorbell spacing, a 7.5-second ready
/// // timeout and memory pages of 4 KiB to 64 KiB.
/// let capabilities = Capabilities::new(0x0040_0000_0f00_07ff);
/// assert_eq!(capabilities.maximum_queue_entries(), 2048);
/// assert_eq!(capabilities.doorbell_stride_exponent(), 0);
/// assert_eq!(capabilities.timeout_in_500_millisecond_units(), 15);
/// assert_eq!(capabilities.minimum_page_size_bytes(), 4096);
/// assert_eq!(capabilities.maximum_page_size_bytes(), 65536);
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Capabilities(u64);

impl Capabilities {
    /// The register's 64-bit value, as read from offset
    /// [`crate::registers::CONTROLLER_CAPABILITIES_REGISTER`].
    #[must_use]
    pub const fn new(raw: u64) -> Self {
        Capabilities(raw)
    }

    /// The register's 64-bit value, every bit as read, reserved ones included.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// **The Base Address Register 0 (BAR0) offset of queue `queue_id`'s doorbell**, spaced by
    /// this controller's Doorbell Stride ([`Capabilities::doorbell_stride_exponent`]). Queue 0 is
    /// the admin pair. Submission tails are even doorbells and completion heads odd (sections
    /// 3.1.24 and 3.1.25): doorbell `2 * queue_id + role` lies at
    /// `0x1000 + index * (4 << CAP.DSTRD)`.
    ///
    /// Every input has an offset: the widest stride and the last queue stay below `2^35`, which
    /// fits a `u64`. A controller with a wide stride spaces its doorbells up to 128 KiB apart, so
    /// a caller that maps less of BAR0 than the doorbells it rings checks the offset against its
    /// mapping.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{Capabilities, Doorbell};
    ///
    /// // A controller reporting a Doorbell Stride of 0, so doorbells are 4 bytes apart.
    /// let capabilities = Capabilities::new(0);
    ///
    /// // The admin queue (queue 0), then a first I/O queue pair.
    /// assert_eq!(capabilities.doorbell(0, Doorbell::SubmissionTail), 0x1000);
    /// assert_eq!(capabilities.doorbell(0, Doorbell::CompletionHead), 0x1004);
    /// assert_eq!(capabilities.doorbell(1, Doorbell::SubmissionTail), 0x1008);
    /// assert_eq!(capabilities.doorbell(1, Doorbell::CompletionHead), 0x100c);
    ///
    /// // A Doorbell Stride of 2 spaces them 16 bytes apart.
    /// let wide = Capabilities::new(2 << 32);
    /// assert_eq!(wide.doorbell(1, Doorbell::SubmissionTail), 0x1020);
    /// ```
    #[must_use]
    #[doc(alias = "SQyTDBL")]
    #[doc(alias = "CQyHDBL")]
    pub fn doorbell(&self, queue_id: u16, role: Doorbell) -> u64 {
        let index = 2 * u64::from(queue_id)
            + match role {
                Doorbell::SubmissionTail => 0,
                Doorbell::CompletionHead => 1,
            };
        registers::FIRST_DOORBELL_REGISTER + index * (4u64 << self.doorbell_stride_exponent())
    }

    /// Maximum Queue Entries Supported (`CAP.MQES`), converted from the register's 0-based field
    /// to a count. A caller creates no queue deeper than this.
    #[doc(alias = "CAP.MQES")]
    #[doc(alias = "MQES")]
    pub fn maximum_queue_entries(self) -> u32 {
        (self.0 as u32 & 0xffff) + 1
    }
    /// Doorbell Stride (`CAP.DSTRD`), the raw 4-bit exponent field, not a byte count. The stride in
    /// bytes is `2^(2 + value)`, so the value is at most 15 and the stride at most `4 << 15` bytes
    /// (a shift of 17); doorbell N is at `0x1000 + N * (4 << value)`, and the multiply cannot
    /// overflow a u64 for any real doorbell index. Base Specification 2.4, `CAP`
    /// (section 3.1.4) and the doorbell register offsets (section 8.2.3).
    #[doc(alias = "CAP.DSTRD")]
    #[doc(alias = "DSTRD")]
    pub fn doorbell_stride_exponent(self) -> u32 {
        (self.0 >> 32) as u32 & 0xf
    }
    /// Timeout (`CAP.TO`) for the ready bit to follow the enable bit, in units of 500 milliseconds.
    #[doc(alias = "CAP.TO")]
    #[doc(alias = "TO")]
    pub fn timeout_in_500_millisecond_units(self) -> u32 {
        (self.0 >> 24) as u32 & 0xff
    }
    /// Memory Page Size Minimum (`CAP.MPSMIN`), as a byte count (the field is `2^(12+MPSMIN)`).
    /// The page size a driver passes to [`crate::enabled_controller_configuration`] is at least
    /// this.
    #[doc(alias = "CAP.MPSMIN")]
    #[doc(alias = "MPSMIN")]
    pub fn minimum_page_size_bytes(self) -> u64 {
        1u64 << (12 + ((self.0 >> 48) & 0xf))
    }
    /// Memory Page Size Maximum (`CAP.MPSMAX`), as a byte count (the field is `2^(12+MPSMAX)`).
    /// The page size a driver passes to [`crate::enabled_controller_configuration`] is at most
    /// this.
    #[doc(alias = "CAP.MPSMAX")]
    #[doc(alias = "MPSMAX")]
    pub fn maximum_page_size_bytes(self) -> u64 {
        1u64 << (12 + ((self.0 >> 52) & 0xf))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_fields_decode_from_their_specified_positions() {
        // A default QEMU nvme device reports a value in this family: MQES=0x7ff, TO=0xf, DSTRD=0,
        // MPSMIN=0. Build one by hand and read every field back.
        let capabilities =
            Capabilities::new(0x7ffu64 | (0xf << 24) | (2 << 32) | (1 << 48) | (3 << 52));
        assert_eq!(capabilities.maximum_queue_entries(), 0x800);
        assert_eq!(capabilities.timeout_in_500_millisecond_units(), 0xf);
        assert_eq!(capabilities.doorbell_stride_exponent(), 2);
        assert_eq!(capabilities.minimum_page_size_bytes(), 8192);
        assert_eq!(capabilities.maximum_page_size_bytes(), 32768);
        assert_eq!(
            capabilities.raw(),
            0x7ffu64 | (0xf << 24) | (2 << 32) | (1 << 48) | (3 << 52)
        );
    }

    #[test]
    fn doorbells_land_where_the_specification_puts_them() {
        // Sections 3.1.24 and 3.1.25 worked example, stride 0: SQ0 tail at 0x1000, CQ0 head at
        // 0x1004, SQ1 tail 0x1008, CQ1 head 0x100c.
        let narrow = Capabilities::new(0);
        assert_eq!(narrow.doorbell(0, Doorbell::SubmissionTail), 0x1000);
        assert_eq!(narrow.doorbell(0, Doorbell::CompletionHead), 0x1004);
        assert_eq!(narrow.doorbell(1, Doorbell::SubmissionTail), 0x1008);
        assert_eq!(narrow.doorbell(1, Doorbell::CompletionHead), 0x100c);
        // A stride spreads them: with DSTRD=2 each doorbell is 16 bytes apart.
        assert_eq!(
            Capabilities::new(2 << 32).doorbell(1, Doorbell::SubmissionTail),
            0x1020
        );
        // The stride comes from bits 32:35 alone: the bits beside it move nothing.
        let crowded = Capabilities::new(!(0xf << 32) | (2 << 32));
        assert_eq!(crowded.doorbell(1, Doorbell::SubmissionTail), 0x1020);
        // The widest stride and the last queue still fit.
        assert_eq!(
            Capabilities::new(0xf << 32).doorbell(u16::MAX, Doorbell::CompletionHead),
            0x1000 + (2 * u64::from(u16::MAX) + 1) * (4 << 15)
        );
    }
}
