//! **Ring arithmetic**: where the next command lands, where the next completion appears and which
//! phase marks it fresh.

use crate::completion::Completion;

/// A submission ring's driver-side state: where the next command lands and what tail value to
/// ring. The controller's consumption (via [`Completion::submission_queue_head`]) is recorded by
/// [`SubmissionQueue::record_head`], and [`SubmissionQueue::push`] answers `None` when the ring is
/// full, keeping one slot empty so a full ring is distinguishable from an empty one.
///
/// The ring is neither `Clone` nor `Copy`: a copy would hand out the same slots as the original,
/// and two commands would land in one entry.
#[derive(Debug, PartialEq, Eq)]
pub struct SubmissionQueue {
    pub(crate) entries: u16,
    pub(crate) tail: u16,
    /// The controller's head, updated from each completion's [`Completion::submission_queue_head`].
    pub(crate) head: u16,
}

impl SubmissionQueue {
    /// An exact copy, for a test or proof that checks a refusal leaves the ring unchanged.
    #[cfg(any(test, kani))]
    pub(crate) fn duplicate(&self) -> Self {
        SubmissionQueue {
            entries: self.entries,
            tail: self.tail,
            head: self.head,
        }
    }

    /// A fresh ring of `entries` slots (at least 2: a one-slot ring cannot distinguish full from
    /// empty in tail/head form, and the specification's minimum queue size is 2).
    ///
    /// `entries` is a `u16`, so a ring holds at most 65,535 entries, where the specification allows
    /// a controller to accept 65,536 ([`crate::Capabilities::maximum_queue_entries`]). A caller
    /// that wants the deepest queue such a controller accepts creates one of 65,535 entries.
    ///
    /// # Panics
    ///
    /// On `entries` below 2.
    pub fn new(entries: u16) -> Self {
        assert!(
            entries >= 2,
            "a submission queue holds at least two entries"
        );
        SubmissionQueue {
            entries,
            tail: 0,
            head: 0,
        }
    }

    /// Claim the slot for one command: returns the slot index to write, advancing the tail. The
    /// caller then rings [`crate::Capabilities::doorbell`] with [`SubmissionQueue::tail`]. Returns `None`, and
    /// changes nothing, when the ring is full: the controller has not yet consumed enough
    /// commands, and the caller decides whether that is a bug or a reason to wait.
    ///
    /// The caller issues a write barrier between the stores of the entry in the slot and the write
    /// of the tail doorbell, so that a weakly ordered host never lets the controller fetch the
    /// entry before its contents arrive.
    #[must_use = "the slot is where the caller writes the command"]
    pub fn push(&mut self) -> Option<u16> {
        let next = (self.tail + 1) % self.entries;
        if next == self.head {
            return None;
        }
        let slot = self.tail;
        self.tail = next;
        Some(slot)
    }

    /// The tail value to write to the doorbell after [`SubmissionQueue::push`].
    pub fn tail(&self) -> u16 {
        self.tail
    }

    /// The controller's head as last recorded by [`SubmissionQueue::record_head`]: the oldest
    /// slot the controller has not yet consumed.
    pub fn head(&self) -> u16 {
        self.head
    }

    /// Record the controller's consumption, from a completion's `submission_queue_head`.
    ///
    /// The value comes from the controller, so it is checked rather than trusted. The controller
    /// consumes commands in order and never past the tail, so its head can only move forward from
    /// the one last recorded, round the ring, as far as [`SubmissionQueue::tail`].
    ///
    /// # Errors
    ///
    /// [`ImpossibleHeadError`] for any other value: one outside the ring, one behind the recorded
    /// head or one past the tail. The ring is left as it was, since accepting the value would let
    /// [`SubmissionQueue::push`] hand out slots holding commands the controller has not read.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::SubmissionQueue;
    ///
    /// let mut queue = SubmissionQueue::new(4);
    /// assert_eq!(queue.push(), Some(0));
    /// assert_eq!(queue.push(), Some(1)); // the tail is now 2
    ///
    /// assert!(queue.record_head(1).is_ok()); // one command consumed
    /// assert!(queue.record_head(3).is_err()); // past the tail: never submitted
    /// assert!(queue.record_head(0).is_err()); // behind the recorded head
    /// assert!(queue.record_head(9).is_err()); // outside the ring
    /// assert_eq!((queue.head(), queue.tail()), (1, 2), "a refused head changes nothing");
    /// assert!(queue.record_head(2).is_ok()); // the controller caught up
    /// ```
    pub fn record_head(&mut self, head: u16) -> Result<(), ImpossibleHeadError> {
        if head >= self.entries {
            return Err(ImpossibleHeadError { head });
        }
        // How far each value lies ahead of the recorded head, going round the ring.
        let entries = u32::from(self.entries);
        let ahead = |slot: u16| (u32::from(slot) + entries - u32::from(self.head)) % entries;
        if ahead(head) > ahead(self.tail) {
            return Err(ImpossibleHeadError { head });
        }
        self.head = head;
        Ok(())
    }
}

/// **A submission queue head the controller cannot have reached**, refused by
/// [`SubmissionQueue::record_head`]: outside the ring, behind the head already recorded, or past
/// the tail. A controller that reports one is broken or hostile, and the driver decides what to do
/// with it (reset the controller, fail the queue); the ring itself is unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub struct ImpossibleHeadError {
    /// The head the controller reported.
    pub head: u16,
}

impl core::fmt::Display for ImpossibleHeadError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(
            formatter,
            "the controller reported submission queue head {}, which it cannot have reached",
            self.head
        )
    }
}

impl core::error::Error for ImpossibleHeadError {}

/// A completion ring's driver-side state: where the next completion will appear and which phase
/// value marks it as fresh. The phase starts true (the ring starts zeroed, so the controller's
/// first lap writes 1s) and flips every time the head wraps. A ring holds at least two entries,
/// the specification's minimum queue size, and [`CompletionQueue::new`] refuses fewer.
///
/// # Examples
///
/// A zeroed ring reads as phase 0, the first lap writes 1s, and every lap flips:
///
/// ```
/// use non_volatile_memory_express::{Completion, CompletionQueue};
///
/// let mut queue = CompletionQueue::new(2); // a two-slot ring, so it laps quickly
///
/// // The initial zeros. Phase 0 against an expected phase of 1: not ours, do not read the result.
/// let stale = Completion::from_dwords([0, 0, 0, 0]);
/// assert!(!queue.is_owned(&stale));
///
/// // The controller's first completion, phase bit set, for command id 7.
/// let fresh = Completion::from_dwords([0, 0, 0, 7 | (1 << 16)]);
/// assert!(queue.is_owned(&fresh));
/// assert_eq!(fresh.command_id.get(), 7);
/// assert!(fresh.is_success());
/// assert_eq!(queue.pop(), 1); // the value the driver writes to the completion head doorbell
///
/// // Slot 1, same lap, still phase 1.
/// assert!(queue.is_owned(&fresh));
/// assert_eq!(queue.pop(), 0); // wrapped, so the expected phase flipped
///
/// // Now the ring has lapped, and last lap's entries are the stale ones. This is the whole trick:
/// // the bytes in slot 0 have not changed, and their meaning has.
/// assert!(!queue.is_owned(&fresh));
/// assert!(queue.is_owned(&stale));
/// ```
///
/// The ring is neither `Clone` nor `Copy`: a copy would expect the same slots as the original,
/// and one completion would be popped twice.
#[derive(Debug, PartialEq, Eq)]
pub struct CompletionQueue {
    pub(crate) entries: u16,
    pub(crate) head: u16,
    pub(crate) phase: bool,
}

impl CompletionQueue {
    /// An exact copy, for a test that checks a refusal leaves the ring unchanged.
    #[cfg(test)]
    pub(crate) fn duplicate(&self) -> Self {
        CompletionQueue {
            entries: self.entries,
            head: self.head,
            phase: self.phase,
        }
    }

    /// A fresh ring of `entries` slots, phase starting true (see the struct docs).
    ///
    /// `entries` is a `u16`, so a ring holds at most 65,535 entries, where the specification allows
    /// a controller to accept 65,536 ([`crate::Capabilities::maximum_queue_entries`]). A caller
    /// that wants the deepest queue such a controller accepts creates one of 65,535 entries.
    ///
    /// # Panics
    ///
    /// On `entries` below 2.
    pub fn new(entries: u16) -> Self {
        assert!(
            entries >= 2,
            "a completion queue holds at least two entries"
        );
        CompletionQueue {
            entries,
            head: 0,
            phase: true,
        }
    }

    /// The slot to poll for the next completion.
    pub fn head(&self) -> u16 {
        self.head
    }

    /// True when a fresh entry on this lap carries its phase tag set: true on the first lap,
    /// flipped at every wrap. Compare it with [`Completion::is_phase_tag_set`] on dword 3 before
    /// reading the rest of the entry.
    pub fn expects_phase_tag_set(&self) -> bool {
        self.phase
    }

    /// Does this completion belong to the driver yet? True when its phase tag matches the phase
    /// this lap expects; a stale entry (last lap's, or the initial zeros) fails the match.
    ///
    /// Ownership is the phase tag and nothing else. An entry with a fresh phase and a command
    /// identifier the driver never issued passes, so the caller matches
    /// [`Completion::command_id`] and [`Completion::submission_queue_id`] against its commands in
    /// flight.
    ///
    /// On a weakly ordered host, the caller reads dword 3 of the slot first and tests its phase
    /// bit (bit 16), with [`Completion::is_phase_tag_set`] against
    /// [`CompletionQueue::expects_phase_tag_set`]. Only after it matches does the caller issue a read barrier and read dwords 0 to 2; reading
    /// all four before the test can pair a fresh phase with a stale head and command identifier.
    pub fn is_owned(&self, completion: &Completion) -> bool {
        completion.phase == self.phase
    }

    /// Consume the entry at the head: advance, flipping the expected phase on wrap. Returns the
    /// new head, which the caller writes to this queue's completion head doorbell
    /// ([`crate::Capabilities::doorbell`]).
    ///
    /// It advances whether or not the entry at the head belonged to the driver, so a caller pops
    /// only after [`CompletionQueue::is_owned`] said yes. [`CompletionQueue::pop_if_owned`] does
    /// both in one call.
    #[must_use = "the new head is what the caller writes to the completion head doorbell"]
    pub fn pop(&mut self) -> u16 {
        self.head += 1;
        if self.head == self.entries {
            self.head = 0;
            self.phase = !self.phase;
        }
        self.head
    }

    /// Consume the entry at the head if it belongs to the driver: when `completion`, decoded from
    /// the slot at [`CompletionQueue::head`], passes [`CompletionQueue::is_owned`], advance as
    /// [`CompletionQueue::pop`] does and return the new head. `None` for a stale entry, with the
    /// queue unchanged, so a caller that polls with it cannot lose its place in the phase.
    ///
    /// # Examples
    ///
    /// ```
    /// use non_volatile_memory_express::{Completion, CompletionQueue};
    ///
    /// let mut queue = CompletionQueue::new(2);
    /// let stale = Completion::from_dwords([0; 4]); // the zeros the ring starts with
    /// assert_eq!(queue.pop_if_owned(&stale), None);
    /// assert_eq!(queue.head(), 0);
    ///
    /// let fresh = Completion::from_dwords([0, 0, 1, 7 | (1 << 16)]); // phase set, identifier 7
    /// assert_eq!(queue.pop_if_owned(&fresh), Some(1)); // write 1 to the head doorbell
    /// ```
    #[must_use = "the new head is what the caller writes to the completion head doorbell"]
    pub fn pop_if_owned(&mut self, completion: &Completion) -> Option<u16> {
        if !self.is_owned(completion) {
            return None;
        }
        Some(self.pop())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_phase_flips_every_lap_and_only_at_the_wrap() {
        let mut queue = CompletionQueue::new(3);
        let mut flips = 0;
        let mut last = true;
        for _ in 0..9 {
            assert!(queue.head() < 3);
            let _ = queue.pop();
            let phase_now = queue.is_owned(&Completion::from_dwords([0, 0, 0, 1 << 16]));
            if phase_now != last {
                flips += 1;
                last = phase_now;
            }
        }
        assert_eq!(flips, 3, "nine pops of a 3-ring wrap exactly three times");
    }

    #[test]
    fn the_expected_phase_starts_true_and_agrees_with_is_owned_on_every_lap() {
        let mut queue = CompletionQueue::new(2);
        for lap in 0..4 {
            assert_eq!(queue.expects_phase_tag_set(), lap % 2 == 0, "lap {lap}");
            for double_word_three in [0, 1 << 16] {
                assert_eq!(
                    Completion::is_phase_tag_set(double_word_three)
                        == queue.expects_phase_tag_set(),
                    queue.is_owned(&Completion::from_dwords([0, 0, 0, double_word_three]))
                );
            }
            let _ = queue.pop();
            let _ = queue.pop();
        }
    }

    #[test]
    fn pop_if_owned_advances_on_an_owned_entry_and_on_nothing_else() {
        let mut queue = CompletionQueue::new(2);
        let (zeros, ones) = (
            Completion::from_dwords([0; 4]),
            Completion::from_dwords([0, 0, 0, 1 << 16]),
        );
        // Two laps: phase 1 entries are fresh on the first, phase 0 entries on the second.
        for (fresh, stale) in [(ones, zeros), (zeros, ones)] {
            for expected in [1, 0] {
                let before = queue.duplicate();
                assert_eq!(queue.pop_if_owned(&stale), None);
                assert_eq!(queue, before, "a stale entry changes nothing");
                assert_eq!(queue.pop_if_owned(&fresh), Some(expected));
                assert_eq!(queue.head(), expected);
            }
        }
        assert!(
            queue.expects_phase_tag_set(),
            "two wraps flip the phase back"
        );
    }

    #[test]
    fn head_reports_the_actual_next_slot_not_a_constant() {
        // A bound check alone is satisfied by a constant 0 or 1. Assert the actual progression.
        let mut queue = CompletionQueue::new(4);
        assert_eq!(queue.head(), 0);
        let _ = queue.pop();
        assert_eq!(queue.head(), 1);
        let _ = queue.pop();
        assert_eq!(queue.head(), 2);
    }

    #[test]
    fn the_submission_ring_walks_its_slots_in_order() {
        let mut queue = SubmissionQueue::new(4);
        // With completions consuming as we go (head following), the ring cycles forever.
        for i in 0..12u16 {
            assert_eq!(queue.push(), Some(i % 4));
            assert_eq!(queue.tail(), (i + 1) % 4);
            queue.record_head(queue.tail()).unwrap(); // the controller caught up
        }
    }

    #[test]
    fn a_full_submission_ring_refuses_a_push_and_changes_nothing() {
        let mut queue = SubmissionQueue::new(2);
        // Tail 1, head 0: one free slot left is the full condition.
        assert_eq!(queue.push(), Some(0));
        let full = queue.duplicate();
        assert_eq!(queue.push(), None);
        assert_eq!(queue, full, "a refused push leaves the ring as it was");
        // The controller consumes the command, and the ring accepts another.
        queue.record_head(1).unwrap();
        assert_eq!(queue.push(), Some(1));
    }

    /// Every head a four-slot ring can be told, from every recorded head and tail: accepted
    /// exactly when it lies between the two going round the ring, and refused otherwise with the
    /// ring unchanged. The wrap cases (a tail behind the head in slot order) are where a plain
    /// `head <= reported <= tail` comparison and the modular one part ways.
    #[test]
    fn record_head_accepts_exactly_the_heads_between_the_recorded_head_and_the_tail() {
        for head in 0..4u16 {
            for tail in 0..4u16 {
                for reported in 0..6u16 {
                    let mut queue = SubmissionQueue {
                        entries: 4,
                        tail,
                        head,
                    };
                    let before = queue.duplicate();
                    let mut slot = head;
                    let mut reachable = false;
                    loop {
                        reachable |= slot == reported;
                        if slot == tail {
                            break;
                        }
                        slot = (slot + 1) % 4;
                    }
                    let result = queue.record_head(reported);
                    assert_eq!(
                        result.is_ok(),
                        reachable,
                        "head {head}, tail {tail}, reported {reported}"
                    );
                    if reachable {
                        assert_eq!(queue.head(), reported);
                        assert_eq!(queue.tail(), tail);
                    } else {
                        assert_eq!(result, Err(ImpossibleHeadError { head: reported }));
                        assert_eq!(queue, before, "a refused head changes nothing");
                    }
                }
            }
        }
    }

    /// The largest ring there is, so the modular distance cannot overflow on the way.
    #[test]
    fn record_head_on_the_largest_ring_wraps_without_overflow() {
        let mut queue = SubmissionQueue {
            entries: u16::MAX,
            tail: 1,
            head: u16::MAX - 1,
        };
        assert!(queue.record_head(u16::MAX).is_err(), "outside the ring");
        assert!(queue.record_head(2).is_err(), "past the tail");
        assert!(queue.record_head(0).is_ok(), "across the wrap");
        assert_eq!(queue.head(), 0);
    }

    #[test]
    fn an_impossible_head_says_which_head_it_was() {
        extern crate std;
        use std::string::ToString;
        let error = SubmissionQueue::new(2).record_head(7).unwrap_err();
        assert_eq!(
            error.to_string(),
            "the controller reported submission queue head 7, which it cannot have reached"
        );
    }
}
