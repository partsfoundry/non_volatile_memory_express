//! **Physical Region Page pointers** (section 4.3, Physical Region Page Entry and List): the two
//! pointer words a data transfer carries, and the list a longer transfer needs.

use crate::PageSize;

/// **The two Physical Region Page pointers of one transfer**: PRP1 and PRP2, as a command carries
/// them. `second_entry` is zero when one page holds the whole transfer.
#[doc(alias = "PRP")]
#[doc(alias = "physical region page")]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PhysicalRegionPagePair {
    /// PRP1: the transfer's first byte, which may carry an offset into its page.
    pub first_entry: u64,
    /// PRP2: the next page boundary when the transfer spills into a second page, otherwise zero.
    pub second_entry: u64,
}

/// **Physical Region Page pair** (PRP1 and PRP2, section 4.3, Physical Region Page Entry and
/// List): the two PRP words for one data transfer of `length_bytes` at physical
/// `base_physical_address`, against pages of `page_size`. PRP1 may carry an offset; every later
/// page pointer must not. One page of data needs only PRP1; a transfer spilling into a second page
/// puts that page in PRP2; anything longer needs a PRP *list*, which
/// [`physical_region_page_list`] builds.
///
/// # Errors
///
/// - [`PhysicalRegionPageError::EmptyTransfer`] when `length_bytes` is 0.
/// - [`PhysicalRegionPageError::BeyondAddressSpace`] when the transfer's end, or the page after
///   its first, lies past the 64-bit address space.
/// - [`PhysicalRegionPageError::NeedsList`] when the transfer touches more than two pages.
///
/// # Examples
///
/// ```
/// use non_volatile_memory_express::{
///     PageSize, PhysicalRegionPageError, PhysicalRegionPagePair, physical_region_page_pair,
/// };
///
/// let page_size = PageSize::new(4096)?;
///
/// // A page-aligned block: one pointer is enough.
/// let aligned = physical_region_page_pair(0x4000_0000, 4096, page_size)?;
/// assert_eq!(aligned, PhysicalRegionPagePair { first_entry: 0x4000_0000, second_entry: 0 });
///
/// // The same block, offset half a page: it spills, so the second entry carries the next page
/// // boundary, with no offset of its own, as the specification requires of PRP2.
/// let straddling = physical_region_page_pair(0x4000_0800, 4096, page_size)?;
/// assert_eq!(straddling.first_entry, 0x4000_0800);
/// assert_eq!(straddling.second_entry, 0x4000_1000);
///
/// // Three pages would need a list, and the refusal says how many pages the transfer touches.
/// assert!(matches!(
///     physical_region_page_pair(0x4000_0000, 3 * 4096, page_size),
///     Err(PhysicalRegionPageError::NeedsList { pages: 3, .. })
/// ));
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[doc(alias = "physical region page")]
#[doc(alias = "PRP")]
pub fn physical_region_page_pair(
    base_physical_address: u64,
    length_bytes: u64,
    page_size: PageSize,
) -> Result<PhysicalRegionPagePair, PhysicalRegionPageError> {
    let pages = pages_touched(base_physical_address, length_bytes, page_size)?;
    let page_size_bytes = page_size.size_bytes();
    match pages {
        1 => Ok(PhysicalRegionPagePair {
            first_entry: base_physical_address,
            second_entry: 0,
        }),
        // The second pointer is the next page boundary after the base, offset-free by
        // construction. Checked: a base in the last page of the address space has no next
        // boundary.
        2 => Ok(PhysicalRegionPagePair {
            first_entry: base_physical_address,
            second_entry: (base_physical_address & !(page_size_bytes - 1))
                .checked_add(page_size_bytes)
                .ok_or(PhysicalRegionPageError::BeyondAddressSpace {
                    base_physical_address,
                    length_bytes,
                })?,
        }),
        _ => Err(PhysicalRegionPageError::NeedsList { pages }),
    }
}

/// How many pages of `page_size` a transfer of `length_bytes` at `base_physical_address`
/// touches, at least 1; refused when the transfer is empty or its end wraps.
fn pages_touched(
    base_physical_address: u64,
    length_bytes: u64,
    page_size: PageSize,
) -> Result<u64, PhysicalRegionPageError> {
    if length_bytes == 0 {
        return Err(PhysicalRegionPageError::EmptyTransfer);
    }
    let offset = base_physical_address & (page_size.size_bytes() - 1);
    let end =
        offset
            .checked_add(length_bytes)
            .ok_or(PhysicalRegionPageError::BeyondAddressSpace {
                base_physical_address,
                length_bytes,
            })?;
    Ok(end.div_ceil(page_size.size_bytes()))
}

/// **Physical Region Page list**: the PRP1 and PRP2 of one transfer of `length_bytes` at physical
/// `base_physical_address`, against pages of `page_size`, for a transfer of any length one list
/// page can carry. A transfer of one or two pages gets the same pair as
/// [`physical_region_page_pair`], and `list` is left as it was. A longer one gets PRP1 as the base
/// and PRP2 as `list_physical_address`, and the function writes the transfer's later pages, one
/// page-aligned entry each in order, into the start of `list`, the memory the caller has mapped at
/// `list_physical_address`. The caller keeps that memory unchanged until the command completes.
///
/// Each entry is a host `u64`, and the controller reads little-endian 64-bit entries, so a caller
/// on a big-endian host writes each entry's `to_le_bytes` to the list memory instead. A
/// page-aligned list holds `page_size.size_bytes() / 8` entries: a 4 KiB page carries up to 513 pages.
///
/// # Errors
///
/// Every refusal leaves `list` unchanged.
/// - [`PhysicalRegionPageError::EmptyTransfer`] when `length_bytes` is 0.
/// - [`PhysicalRegionPageError::BeyondAddressSpace`] when the transfer's end, or its last page,
///   lies past the 64-bit address space.
/// - [`PhysicalRegionPageError::MisalignedList`] when `list_physical_address` is not 8-byte
///   aligned.
/// - [`PhysicalRegionPageError::ListCrossesPage`] when the entries would cross from the list's
///   page into the next, which the specification chains through a pointer in the page's last
///   entry and this function does not build.
/// - [`PhysicalRegionPageError::ListTooShort`] when the entries are more than `list` holds.
///
/// # Examples
///
/// ```
/// use non_volatile_memory_express::{PageSize, PhysicalRegionPagePair, physical_region_page_list};
///
/// // Three pages starting half a page in: PRP1 carries the offset, and the list the two pages
/// // after it.
/// let page_size = PageSize::new(4096)?;
/// let mut list = [0u64; 512]; // one 4 KiB page, mapped at physical 0x9000
/// let pair = physical_region_page_list(0x4000_0800, 3 * 4096, page_size, &mut list, 0x9000)?;
/// assert_eq!(pair, PhysicalRegionPagePair { first_entry: 0x4000_0800, second_entry: 0x9000 });
/// assert_eq!(list[..4], [0x4000_1000, 0x4000_2000, 0x4000_3000, 0]);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[doc(alias = "physical region page")]
#[doc(alias = "PRP")]
#[doc(alias = "PRP list")]
pub fn physical_region_page_list(
    base_physical_address: u64,
    length_bytes: u64,
    page_size: PageSize,
    list: &mut [u64],
    list_physical_address: u64,
) -> Result<PhysicalRegionPagePair, PhysicalRegionPageError> {
    let pages = pages_touched(base_physical_address, length_bytes, page_size)?;
    if pages <= 2 {
        return physical_region_page_pair(base_physical_address, length_bytes, page_size);
    }
    let page_size_bytes = page_size.size_bytes();
    // Every page after the first takes one entry, and the entries must stay in the list's page.
    let entries = pages - 1;
    if list_physical_address % 8 != 0 {
        return Err(PhysicalRegionPageError::MisalignedList {
            list_physical_address,
        });
    }
    let room = (page_size_bytes - (list_physical_address & (page_size_bytes - 1))) / 8;
    if entries > room {
        return Err(PhysicalRegionPageError::ListCrossesPage { entries, room });
    }
    if entries > list.len() as u64 {
        return Err(PhysicalRegionPageError::ListTooShort {
            entries,
            list_entries: list.len(),
        });
    }
    let first_page = base_physical_address & !(page_size_bytes - 1);
    entries
        .checked_mul(page_size_bytes)
        .and_then(|span| first_page.checked_add(span))
        .ok_or(PhysicalRegionPageError::BeyondAddressSpace {
            base_physical_address,
            length_bytes,
        })?;
    let mut page = first_page;
    for entry in &mut list[..entries as usize] {
        page += page_size_bytes;
        *entry = page;
    }
    Ok(PhysicalRegionPagePair {
        first_entry: base_physical_address,
        second_entry: list_physical_address,
    })
}

/// **A transfer the pointer builders cannot express**, refused by [`physical_region_page_pair`]
/// or [`physical_region_page_list`]. Each variant carries what it refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum PhysicalRegionPageError {
    /// The transfer is 0 bytes long, which no command carries.
    EmptyTransfer,
    /// The transfer's end, or one of its pages, lies past the 64-bit address space.
    BeyondAddressSpace {
        /// The transfer's first byte.
        base_physical_address: u64,
        /// The transfer's length, in bytes.
        length_bytes: u64,
    },
    /// The transfer touches more than two pages, so it needs a list, which
    /// [`physical_region_page_list`] builds.
    NeedsList {
        /// The pages the transfer touches.
        pages: u64,
    },
    /// The list's address is not 8-byte aligned, as each 64-bit entry must be.
    MisalignedList {
        /// The list's address.
        list_physical_address: u64,
    },
    /// The entries would run past the end of the list's page.
    ListCrossesPage {
        /// The entries the transfer needs.
        entries: u64,
        /// The entries left in the list's page from its address.
        room: u64,
    },
    /// The entries are more than the caller's list holds.
    ListTooShort {
        /// The entries the transfer needs.
        entries: u64,
        /// The entries the caller's list holds.
        list_entries: usize,
    },
}

impl core::fmt::Display for PhysicalRegionPageError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            PhysicalRegionPageError::EmptyTransfer => {
                formatter.write_str("the transfer is empty, and no command carries 0 bytes")
            }
            PhysicalRegionPageError::BeyondAddressSpace {
                base_physical_address,
                length_bytes,
            } => write!(
                formatter,
                "a transfer of {length_bytes} bytes at {base_physical_address:#x} runs past the \
                 64-bit address space"
            ),
            PhysicalRegionPageError::NeedsList { pages } => write!(
                formatter,
                "the transfer touches {pages} pages, and a pair names at most 2 without a list"
            ),
            PhysicalRegionPageError::MisalignedList {
                list_physical_address,
            } => write!(
                formatter,
                "the list at {list_physical_address:#x} is not 8-byte aligned"
            ),
            PhysicalRegionPageError::ListCrossesPage { entries, room } => write!(
                formatter,
                "the transfer needs {entries} list entries, and the list's page has room for \
                 {room}"
            ),
            PhysicalRegionPageError::ListTooShort {
                entries,
                list_entries,
            } => write!(
                formatter,
                "the transfer needs {entries} list entries, and the list holds {list_entries}"
            ),
        }
    }
}

impl core::error::Error for PhysicalRegionPageError {}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUR_KIBIBYTES: PageSize = match PageSize::new(4096) {
        Ok(page_size) => page_size,
        Err(_) => panic!("4 KiB is a page size"),
    };

    fn pair(
        first_entry: u64,
        next_entry: u64,
    ) -> Result<PhysicalRegionPagePair, PhysicalRegionPageError> {
        Ok(PhysicalRegionPagePair {
            first_entry,
            second_entry: next_entry,
        })
    }

    #[test]
    fn pairs_cover_one_and_two_pages_and_refuse_more() {
        // A page-aligned single page: PRP1 only.
        assert_eq!(
            physical_region_page_pair(0x5000, 4096, FOUR_KIBIBYTES),
            pair(0x5000, 0)
        );
        // An offset transfer spilling into the next page: PRP2 is that page's boundary.
        assert_eq!(
            physical_region_page_pair(0x5800, 4096, FOUR_KIBIBYTES),
            pair(0x5800, 0x6000)
        );
        // Exactly two aligned pages: still expressible.
        assert_eq!(
            physical_region_page_pair(0x5000, 8192, FOUR_KIBIBYTES),
            pair(0x5000, 0x6000)
        );
        // More needs a PRP list.
        assert_eq!(
            physical_region_page_pair(0x5800, 8192, FOUR_KIBIBYTES),
            Err(PhysicalRegionPageError::NeedsList { pages: 3 })
        );
        assert_eq!(
            physical_region_page_pair(0x5000, 0, FOUR_KIBIBYTES),
            Err(PhysicalRegionPageError::EmptyTransfer)
        );
        // A transfer whose end wraps, and a second page past the address space.
        let beyond = |base_physical_address, length_bytes| {
            Err(PhysicalRegionPageError::BeyondAddressSpace {
                base_physical_address,
                length_bytes,
            })
        };
        assert_eq!(
            physical_region_page_pair(0x800, u64::MAX, FOUR_KIBIBYTES),
            beyond(0x800, u64::MAX)
        );
        assert_eq!(
            physical_region_page_pair(!0xfff | 0x800, 4096, FOUR_KIBIBYTES),
            beyond(!0xfff | 0x800, 4096)
        );
    }

    #[test]
    fn a_list_names_every_page_after_the_first_and_nothing_more() {
        let mut list = [0u64; 8];
        // Three aligned pages: the two after the first, in order.
        assert_eq!(
            physical_region_page_list(0x10000, 3 * 4096, FOUR_KIBIBYTES, &mut list, 0x2000),
            pair(0x10000, 0x2000)
        );
        assert_eq!(list, [0x11000, 0x12000, 0, 0, 0, 0, 0, 0]);
        // Three pages from an offset base: four pages spanned, three entries.
        let mut list = [0u64; 8];
        assert_eq!(
            physical_region_page_list(0x10800, 3 * 4096, FOUR_KIBIBYTES, &mut list, 0x2008),
            pair(0x10800, 0x2008)
        );
        assert_eq!(list[..4], [0x11000, 0x12000, 0x13000, 0]);
        // A page size other than 4 KiB walks its own pages.
        let mut list = [0u64; 8];
        let sixteen_kibibytes = PageSize::new(16384).unwrap();
        assert!(
            physical_region_page_list(0x40000, 3 * 16384, sixteen_kibibytes, &mut list, 0).is_ok()
        );
        assert_eq!(list[..3], [0x44000, 0x48000, 0]);
    }

    #[test]
    fn one_or_two_pages_are_the_pair_and_leave_the_list_alone() {
        let mut list = [7u64; 4];
        for (base, length) in [(0x5000, 4096), (0x5800, 4096), (0x5000, 8192), (0x5fff, 2)] {
            assert_eq!(
                physical_region_page_list(base, length, FOUR_KIBIBYTES, &mut list, 0x2000),
                physical_region_page_pair(base, length, FOUR_KIBIBYTES)
            );
        }
        assert_eq!(list, [7; 4]);
    }

    #[test]
    fn a_list_that_cannot_be_built_is_refused_and_writes_nothing() {
        use PhysicalRegionPageError::*;
        let mut list = [7u64; 4];
        let refused = |base, length, list_physical_address, list: &mut [u64], error| {
            assert_eq!(
                physical_region_page_list(
                    base,
                    length,
                    FOUR_KIBIBYTES,
                    list,
                    list_physical_address
                ),
                Err(error)
            );
        };
        refused(0x10000, 0, 0x2000, &mut list, EmptyTransfer);
        refused(
            0x10000,
            3 * 4096,
            0x2004,
            &mut list,
            MisalignedList {
                list_physical_address: 0x2004,
            },
        );
        refused(
            0x10000,
            6 * 4096,
            0x2000,
            &mut list,
            ListTooShort {
                entries: 5,
                list_entries: 4,
            },
        );
        refused(
            0x10000,
            4 * 4096,
            0x2ff0,
            &mut list,
            ListCrossesPage {
                entries: 3,
                room: 2,
            },
        );
        refused(
            !0xfff,
            3 * 4096,
            0x2000,
            &mut list,
            BeyondAddressSpace {
                base_physical_address: !0xfff,
                length_bytes: 3 * 4096,
            },
        );
        refused(
            0x800,
            u64::MAX,
            0x2000,
            &mut list,
            BeyondAddressSpace {
                base_physical_address: 0x800,
                length_bytes: u64::MAX,
            },
        );
        assert_eq!(list, [7; 4]);
        // The entries that fit exactly at the end of the list's page are accepted.
        assert!(
            physical_region_page_list(0x10000, 3 * 4096, FOUR_KIBIBYTES, &mut list, 0x2ff0).is_ok()
        );
        assert_eq!(list, [0x11000, 0x12000, 7, 7]);
        // So are entries that exactly fill the slice the caller gave.
        let mut exact = [0u64; 2];
        assert!(
            physical_region_page_list(0x10000, 3 * 4096, FOUR_KIBIBYTES, &mut exact, 0x2000)
                .is_ok()
        );
        assert_eq!(exact, [0x11000, 0x12000]);
    }

    #[test]
    fn a_page_aligned_list_carries_one_entry_per_eight_bytes_of_its_page() {
        let mut list = [0u64; 513];
        assert!(
            physical_region_page_list(0, 513 * 4096, FOUR_KIBIBYTES, &mut list, 0x1000).is_ok()
        );
        assert_eq!(list[511], 512 * 4096);
        assert_eq!(
            list[512], 0,
            "the 513th slot is outside the list's page and stays unwritten"
        );
        assert_eq!(
            physical_region_page_list(0, 514 * 4096, FOUR_KIBIBYTES, &mut list, 0x1000),
            Err(PhysicalRegionPageError::ListCrossesPage {
                entries: 513,
                room: 512
            })
        );
    }

    #[test]
    fn each_pointer_refusal_prints_what_it_refused() {
        extern crate std;
        use PhysicalRegionPageError::*;
        use std::string::ToString;
        let printed = [
            (
                EmptyTransfer,
                "the transfer is empty, and no command carries 0 bytes",
            ),
            (
                BeyondAddressSpace {
                    base_physical_address: 0x800,
                    length_bytes: 16,
                },
                "a transfer of 16 bytes at 0x800 runs past the 64-bit address space",
            ),
            (
                NeedsList { pages: 3 },
                "the transfer touches 3 pages, and a pair names at most 2 without a list",
            ),
            (
                MisalignedList {
                    list_physical_address: 0x2004,
                },
                "the list at 0x2004 is not 8-byte aligned",
            ),
            (
                ListCrossesPage {
                    entries: 3,
                    room: 2,
                },
                "the transfer needs 3 list entries, and the list's page has room for 2",
            ),
            (
                ListTooShort {
                    entries: 5,
                    list_entries: 4,
                },
                "the transfer needs 5 list entries, and the list holds 4",
            ),
        ];
        for (error, message) in printed {
            assert_eq!(error.to_string(), message);
        }
    }
}
