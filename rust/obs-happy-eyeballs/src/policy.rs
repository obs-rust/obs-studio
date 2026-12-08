//! The pure connect policy of RFC 6555 / RFC 8305: interleave the resolver's
//! families, cap the dispatch ladder, and coalesce the attempts' errors.
//!
//! These are the decisions `shared/happy-eyeballs/happy-eyeballs.c.h` makes
//! between DNS and `connect()`, lifted out of the socket and timer code so
//! Tier 1 and Tier 3 can pin them without a server.

use std::net::SocketAddr;

/// The C `HAPPY_EYEBALLS_DELAY_MS`: how long the first candidate family gets
/// before the next candidate of the other family is started.
pub const DELAY: std::time::Duration = std::time::Duration::from_millis(200);

/// The C `HAPPY_EYEBALLS_MAX_ATTEMPTS`: at most this many candidates are
/// started.
pub const MAX_ATTEMPTS: usize = 6;

/// The C `HAPPY_EYEBALLS_CONNECTION_TIMEOUT_MS`: the default `timedwait`.
pub const CONNECTION_TIMEOUT: std::time::Duration = std::time::Duration::from_millis(25_000);

/// The address family byte the C interleaver compares (`AF_INET` /
/// `AF_INET6`), as plain values so the policy needs no host types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Family {
    /// IPv4 (`AF_INET`).
    V4,
    /// IPv6 (`AF_INET6`).
    V6,
}

impl Family {
    /// The family of `address`.
    pub fn of(address: &SocketAddr) -> Self {
        match address {
            SocketAddr::V4(_) => Self::V4,
            SocketAddr::V6(_) => Self::V6,
        }
    }

    fn other(self) -> Self {
        match self {
            Self::V4 => Self::V6,
            Self::V6 => Self::V4,
        }
    }
}

/// Reorder `addresses` exactly as `build_addr_list()` does before dispatch:
/// while two consecutive IPv4/IPv6 entries share a family, move the next
/// entry of the other family in front of the second one. The first entry is
/// kept, so the resolver's preferred family still goes first.
///
/// Entries that are neither IPv4 nor IPv6 are ignored by the comparisons
/// (the C only enters the splice for `AF_INET`/`AF_INET6`) and stay in place.
pub fn interleave_addresses(addresses: Vec<SocketAddr>) -> Vec<SocketAddr> {
    let mut addresses = addresses;
    let mut prev = 0;
    let mut cur = 1;

    while cur < addresses.len() {
        let prev_family = Family::of(&addresses[prev]);
        let cur_family = Family::of(&addresses[cur]);

        if prev_family == cur_family {
            let target = prev_family.other();
            let mut found = cur + 1;
            while found < addresses.len() && Family::of(&addresses[found]) != target {
                found += 1;
            }

            if found == addresses.len() {
                // We are at the end without the other family; the C exits
                // the loop early.
                break;
            }

            let next = addresses.remove(found);
            addresses.insert(cur, next);

            // The C sets prev to the original cur, now one past the inserted
            // entry, and cur to the node after it.
            prev = cur + 1;
            cur = prev + 1;
        } else {
            prev = cur;
            cur += 1;
        }
    }

    addresses
}

/// The dispatch ladder of `happy_eyeballs_connect()` over already-interleaved
/// addresses: at most [`MAX_ATTEMPTS`], and stop before the first candidate
/// whose family matches the previous candidate (the resolver ran out of the
/// other family, so the previous attempt races alone).
pub fn dispatch_plan(addresses: &[SocketAddr]) -> Vec<SocketAddr> {
    let mut plan = Vec::with_capacity(MAX_ATTEMPTS);
    let mut previous = None;

    for address in addresses.iter().take(MAX_ATTEMPTS) {
        let family = Family::of(address);
        if previous == Some(family) {
            break;
        }
        plan.push(*address);
        previous = Some(family);
    }

    plan
}

/// `coalesce_errors()`: the most common non-zero attempt error, first error
/// winning a tie, or 0 when no attempt recorded an error.
pub fn coalesce_errors(errors: &[i32]) -> i32 {
    let mut modes: Vec<(i32, usize)> = Vec::new();

    for &error in errors.iter().filter(|&&error| error != 0) {
        if let Some((_, count)) = modes.iter_mut().find(|(value, _)| *value == error) {
            *count += 1;
        } else {
            modes.push((error, 1));
        }
    }

    let mut max_count = 0;
    let mut max_value = 0;
    for &(error, count) in &modes {
        if max_count < count {
            max_value = error;
            max_count = count;
        }
    }

    max_value
}
