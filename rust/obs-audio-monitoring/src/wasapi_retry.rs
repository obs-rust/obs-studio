//! When the Windows WASAPI audio monitor may try to open its device again
//! (#8000).
//!
//! The capture callback runs about a hundred times a second, so it must not try
//! on every call. After a failure it waits one second, and twice as long after
//! each further one, up to 30 seconds. Only a packet that plays ends that: a
//! device that opens and then refuses every packet is a failure too.

/// The first wait: one second.
pub const FIRST_WAIT_NS: u64 = 1_000_000_000;
/// The longest wait: 30 seconds.
pub const LONGEST_WAIT_NS: u64 = 30_000_000_000;

/// `monitor->retry_wait` and `monitor->retry_at`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Retry {
    /// The current wait, 0 when nothing failed.
    pub wait_ns: u64,
    /// The time before which there is no next try.
    pub at_ns: u64,
}

impl Retry {
    /// No wait: the next packet may open the device.
    pub const NONE: Self = Self {
        wait_ns: 0,
        at_ns: 0,
    };

    /// The first wait, from `now_ns`.
    #[must_use]
    pub fn first(now_ns: u64) -> Self {
        Self::NONE.after_failure(now_ns)
    }

    /// The wait after one more failure at `now_ns`.
    #[must_use]
    pub fn after_failure(self, now_ns: u64) -> Self {
        let wait_ns = if self.wait_ns == 0 {
            FIRST_WAIT_NS
        } else {
            self.wait_ns.saturating_mul(2).min(LONGEST_WAIT_NS)
        };
        Self {
            wait_ns,
            at_ns: now_ns.saturating_add(wait_ns),
        }
    }

    /// Whether `now_ns` is too early for the next try.
    #[must_use]
    pub fn too_early(self, now_ns: u64) -> bool {
        self.wait_ns != 0 && now_ns < self.at_ns
    }
}
