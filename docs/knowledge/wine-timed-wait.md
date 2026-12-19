---
type: concept
title: std::condition_variable::wait_for deadlocks under Wine 10.0
description: "In the clang-cl cross build, a timed std::condition_variable wait never releases its mutex under Wine before 10.1, so the thread that should wake it blocks until the timeout. Untimed waits work. In cmocka tests, poll an atomic flag against a deadline."
sources: ["#6849", "#5844"]
status: active
stale_after: "the Windows Tier 2 Wine lane runs Wine 10.1 or later"
---

# std::condition_variable::wait_for deadlocks under Wine 10.0

## The trap

The MSVC STL compiles `std::condition_variable::wait_for` and `wait_until` to
`_Cnd_timedwait_for_unchecked`. That function is linked **statically** from
`msvcprt.lib`, not imported from `msvcp140.dll`. It calls
`SleepConditionVariableSRW` directly on the bytes of the STL's `_Cnd_t` and
`_Mtx_t`, and assumes the real msvcp140 layout: a pointer-sized field, then the
SRW lock or condition variable. `_Mtx_lock`, `_Cnd_wait` and `_Cnd_signal` are
still imported from the DLL.

Wine's builtin `msvcp140` used a different layout until Wine 10.1 (commits
757bd790 "Fix field order in _Mtx_t" and 40b0ede2 "Add padding to _Cnd_t").
On older Wine, the timed wait releases the wrong bytes, and Wine's
critical section stays locked. Any thread that then takes the same mutex,
for example to set the flag and notify, blocks until the wait times out. The
waiter then wakes, sees the predicate still false and reports a timeout.
Untimed `wait()` goes through Wine's own `_Cnd_wait` and works.

The Windows Tier 2 lane (`ci/tier2_wine.py`) installs Ubuntu's Wine 10.0. Wine
11, the version on a NixOS workstation, has the fixed layout, so the same `.exe`
passes there. Real Windows is unaffected.

## How it showed up

- #6849: `test_whip_send_queue` failed three of five cases on the Wine lane,
  each after exactly 5 s ("worker never calls send_fn"). Its `SyncGate` used
  `wait_for` and the worker blocked in `Open()`. The same build fails the same
  way under Ubuntu 24.04's Wine 9.0 in Docker and passes under Wine 11.
- `test_disk_space_monitor` (quarantined in `ci/tier2_wine.py` since #5854)
  has the same shape: its gate and the monitor's destructor both use
  `wait_for`, and the test passes under Wine 11.

## What to do instead

1. In a cmocka test, a gate that needs a timeout polls a `std::atomic<bool>`
   against a `steady_clock` deadline with a short `sleep_for`. The bound only
   turns a hang into a failure (see [timing tests](timing-tests.md)).
2. Product code may use `wait_for`, because it runs on real Windows. A test
   that runs such code under Wine 10.0 fails for this reason. That is a
   Wine gap, not a product bug: check this before quarantining it.
