//! **The memory page size**: one checked value that the controller configuration, the pointer
//! builders and a namespace all take, so the size the controller was given is the size the
//! pointers use.

/// **The memory page size** (`CC.MPS`): a power of two from 4 KiB to 128 MiB, the sizes the
/// four-bit Memory Page Size field can name. A driver picks one between
/// [`crate::Capabilities::minimum_page_size_bytes`] and
/// [`crate::Capabilities::maximum_page_size_bytes`], writes it to the controller with
/// [`crate::enabled_controller_configuration`], and passes the same value to every pointer
/// builder, since the controller reads each pointer in pages of this size.
///
/// # Examples
///
/// ```
/// use non_volatile_memory_express::{PageSize, PageSizeError};
///
/// let page_size = PageSize::new(4096)?;
/// assert_eq!(page_size.bytes(), 4096);
/// assert_eq!(page_size.shift(), 12);
/// assert_eq!(PageSize::new(2048), Err(PageSizeError::OutOfRange { bytes: 2048 }));
/// assert_eq!(PageSize::new(12288), Err(PageSizeError::NotPowerOfTwo { bytes: 12288 }));
/// # Ok::<(), PageSizeError>(())
/// ```
#[doc(alias = "MPS")]
#[doc(alias = "CC.MPS")]
#[doc(alias = "memory page size")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct PageSize {
    shift: u8,
}

impl PageSize {
    /// The page size of `bytes`.
    ///
    /// # Errors
    ///
    /// - [`PageSizeError::NotPowerOfTwo`] when `bytes` is not a power of two.
    /// - [`PageSizeError::OutOfRange`] when `bytes` is a power of two below 4 KiB or above
    ///   128 MiB.
    pub const fn new(bytes: u64) -> Result<Self, PageSizeError> {
        if !bytes.is_power_of_two() {
            return Err(PageSizeError::NotPowerOfTwo { bytes });
        }
        let shift = bytes.trailing_zeros();
        if shift < 12 || shift > 27 {
            return Err(PageSizeError::OutOfRange { bytes });
        }
        Ok(PageSize { shift: shift as u8 })
    }

    /// The page size in bytes.
    #[must_use]
    pub const fn bytes(self) -> u64 {
        1 << self.shift
    }

    /// The base-2 logarithm of the page size in bytes, from 12 to 27.
    #[must_use]
    pub const fn shift(self) -> u32 {
        self.shift as u32
    }
}

/// **A page size the controller cannot be given**, refused by [`PageSize::new`]. Each variant
/// carries the size it refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PageSizeError {
    /// The size is not a power of two.
    NotPowerOfTwo {
        /// The size refused, in bytes.
        bytes: u64,
    },
    /// The size is a power of two outside 4 KiB to 128 MiB.
    OutOfRange {
        /// The size refused, in bytes.
        bytes: u64,
    },
}

impl core::fmt::Display for PageSizeError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PageSizeError::NotPowerOfTwo { bytes } => {
                write!(
                    formatter,
                    "a page size of {bytes} bytes is not a power of two"
                )
            }
            PageSizeError::OutOfRange { bytes } => write!(
                formatter,
                "a page size of {bytes} bytes lies outside 4 KiB to 128 MiB"
            ),
        }
    }
}

impl core::error::Error for PageSizeError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_size_accepts_exactly_the_powers_of_two_from_4_kibibytes_to_128_mebibytes() {
        for shift in 0..64 {
            let bytes = 1u64 << shift;
            let accepted = PageSize::new(bytes);
            if (12..=27).contains(&shift) {
                assert_eq!(accepted.map(PageSize::bytes), Ok(bytes));
                assert_eq!(accepted.map(PageSize::shift), Ok(shift));
            } else {
                assert_eq!(accepted, Err(PageSizeError::OutOfRange { bytes }));
            }
        }
        for bytes in [0, 3, 4097, 12288, u64::MAX] {
            assert_eq!(
                PageSize::new(bytes),
                Err(PageSizeError::NotPowerOfTwo { bytes })
            );
        }
    }

    #[test]
    fn each_page_size_refusal_prints_what_it_refused() {
        extern crate std;
        use std::string::ToString;
        assert_eq!(
            PageSizeError::NotPowerOfTwo { bytes: 12288 }.to_string(),
            "a page size of 12288 bytes is not a power of two"
        );
        assert_eq!(
            PageSizeError::OutOfRange { bytes: 2048 }.to_string(),
            "a page size of 2048 bytes lies outside 4 KiB to 128 MiB"
        );
    }
}
