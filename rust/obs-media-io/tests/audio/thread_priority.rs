//! Tier 1 for the audio thread's real-time request (#5770): the order of the
//! methods, the clamps, the CPU-time limit and its guard, the fallbacks and
//! the log line, against a fake host that records every call. No test here
//! changes the scheduling or the limits of the test process.

use obs_media_io::thread_priority::{
    AUDIO_RT_PRIORITY, HIGH_PRIORITY_NICE, Limits, Method, Outcome, Previous, RealtimeHost,
    Service, TimeConstraint, WorkgroupHost, join_audio_workgroup, ns_to_mach_abs, raise,
    raise_high_priority, time_constraint,
};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Call {
    RtprioLimit,
    Direct(u32),
    Limits(Service),
    RttimeLimit(u64, u64),
    ArmDemotion,
    Realtime(Service, u32),
    HighPriority(Service, i32),
}

/// A host whose answers the test sets, and that records each call.
struct Fake {
    rtprio_limit: u64,
    direct: Result<(), String>,
    portal: Result<Limits, String>,
    rtkit: Result<Limits, String>,
    rttime: Result<(), String>,
    arm: Result<(), String>,
    realtime_portal: Result<(), String>,
    realtime_rtkit: Result<(), String>,
    high_portal: Result<(), String>,
    high_rtkit: Result<(), String>,
    calls: Vec<Call>,
}

const RTKIT_DEFAULTS: Limits = Limits {
    max_realtime_priority: 20,
    min_nice_level: -15,
    rttime_usec_max: 200_000,
};

fn refused(what: &str) -> Result<(), String> {
    Err(format!("{what} refused"))
}

impl Fake {
    /// A desktop without RLIMIT_RTPRIO, without the portal, with rtkit.
    fn desktop() -> Self {
        Fake {
            rtprio_limit: 0,
            direct: refused("direct"),
            portal: Err("org.freedesktop.portal.Desktop not running".into()),
            rtkit: Ok(RTKIT_DEFAULTS),
            rttime: Ok(()),
            arm: Ok(()),
            realtime_portal: refused("portal"),
            realtime_rtkit: Ok(()),
            high_portal: refused("portal"),
            high_rtkit: Ok(()),
            calls: Vec::new(),
        }
    }
}

impl RealtimeHost for Fake {
    fn rtprio_limit(&mut self) -> u64 {
        self.calls.push(Call::RtprioLimit);
        self.rtprio_limit
    }
    fn set_direct_realtime(&mut self, priority: u32) -> Result<(), String> {
        self.calls.push(Call::Direct(priority));
        self.direct.clone()
    }
    fn limits(&mut self, service: Service) -> Result<Limits, String> {
        self.calls.push(Call::Limits(service));
        match service {
            Service::Portal => self.portal.clone(),
            Service::Rtkit => self.rtkit.clone(),
        }
    }
    fn set_rttime_limit(&mut self, soft_usec: u64, hard_usec: u64) -> Result<(), String> {
        self.calls.push(Call::RttimeLimit(soft_usec, hard_usec));
        self.rttime.clone()
    }
    fn arm_demotion(&mut self) -> Result<(), String> {
        self.calls.push(Call::ArmDemotion);
        self.arm.clone()
    }
    fn make_realtime(&mut self, service: Service, priority: u32) -> Result<(), String> {
        self.calls.push(Call::Realtime(service, priority));
        match service {
            Service::Portal => self.realtime_portal.clone(),
            Service::Rtkit => self.realtime_rtkit.clone(),
        }
    }
    fn make_high_priority(&mut self, service: Service, nice: i32) -> Result<(), String> {
        self.calls.push(Call::HighPriority(service, nice));
        match service {
            Service::Portal => self.high_portal.clone(),
            Service::Rtkit => self.high_rtkit.clone(),
        }
    }
}

#[test]
fn direct_realtime_when_rlimit_rtprio_allows_it_needs_no_service() {
    let mut host = Fake::desktop();
    host.rtprio_limit = 95;
    host.direct = Ok(());
    let outcome = raise(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::Direct));
    assert_eq!(outcome.priority, AUDIO_RT_PRIORITY as i32);
    assert_eq!(
        host.calls,
        [
            Call::RtprioLimit,
            Call::ArmDemotion,
            Call::Direct(AUDIO_RT_PRIORITY)
        ]
    );
}

#[test]
fn direct_realtime_is_clamped_to_rlimit_rtprio() {
    let mut host = Fake::desktop();
    host.rtprio_limit = 15;
    host.direct = Ok(());
    let outcome = raise(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::Direct));
    assert_eq!(outcome.priority, 15);
    assert_eq!(
        host.calls,
        [Call::RtprioLimit, Call::ArmDemotion, Call::Direct(15)]
    );
}

#[test]
fn portal_comes_before_rtkit_and_sets_the_cpu_time_limit_and_guard_first() {
    let mut host = Fake::desktop();
    host.portal = Ok(Limits {
        max_realtime_priority: 20,
        min_nice_level: -15,
        rttime_usec_max: 200_000,
    });
    host.realtime_portal = Ok(());
    let outcome = raise(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::Realtime(Service::Portal)));
    assert_eq!(outcome.priority, 20);
    assert_eq!(
        host.calls,
        [
            Call::RtprioLimit,
            Call::Limits(Service::Portal),
            Call::RttimeLimit(100_000, 200_000),
            Call::ArmDemotion,
            Call::Realtime(Service::Portal, 20),
        ]
    );
}

#[test]
fn rtkit_when_the_portal_is_missing_with_priority_clamped_to_its_maximum() {
    let mut host = Fake::desktop();
    host.rtkit = Ok(Limits {
        max_realtime_priority: 10,
        ..RTKIT_DEFAULTS
    });
    let outcome = raise(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::Realtime(Service::Rtkit)));
    assert_eq!(outcome.priority, 10);
    assert_eq!(
        host.calls,
        [
            Call::RtprioLimit,
            Call::Limits(Service::Portal),
            Call::Limits(Service::Rtkit),
            Call::RttimeLimit(100_000, 200_000),
            Call::ArmDemotion,
            Call::Realtime(Service::Rtkit, 10),
        ]
    );
    assert_eq!(outcome.reasons.len(), 1, "{:?}", outcome.reasons);
    assert!(
        outcome.reasons[0].contains("not running"),
        "{:?}",
        outcome.reasons
    );
}

/// The guard also covers the direct path: an in-process PipeWire client
/// (the screen capture plugin) can set `RLIMIT_RTTIME` for the process.
#[test]
fn no_direct_realtime_without_the_demotion_guard() {
    let mut host = Fake::desktop();
    host.rtprio_limit = 95;
    host.direct = Ok(());
    host.arm = Err("sigaction failed".into());
    let outcome = raise(&mut host, Previous::Unknown);
    assert!(
        !host.calls.iter().any(|c| matches!(c, Call::Direct(..))),
        "{:?}",
        host.calls
    );
    assert_eq!(outcome.method, Some(Method::HighPriority(Service::Rtkit)));
}

#[test]
fn no_realtime_request_without_the_demotion_guard() {
    let mut host = Fake::desktop();
    host.arm = Err("sigaction failed".into());
    let outcome = raise(&mut host, Previous::Unknown);
    assert!(
        !host.calls.iter().any(|c| matches!(c, Call::Realtime(..))),
        "{:?}",
        host.calls
    );
    // Without real time, the thread still gets high priority.
    assert_eq!(outcome.method, Some(Method::HighPriority(Service::Rtkit)));
}

#[test]
fn no_realtime_request_without_a_cpu_time_limit() {
    for (rttime_usec_max, setrlimit) in [(0, Ok(())), (200_000, refused("setrlimit"))] {
        let mut host = Fake::desktop();
        host.rtkit = Ok(Limits {
            rttime_usec_max,
            ..RTKIT_DEFAULTS
        });
        host.rttime = setrlimit.clone();
        let outcome = raise(&mut host, Previous::Unknown);
        assert!(
            !host.calls.iter().any(|c| matches!(c, Call::Realtime(..))),
            "{rttime_usec_max} {setrlimit:?}: {:?}",
            host.calls
        );
        assert_eq!(outcome.method, Some(Method::HighPriority(Service::Rtkit)));
    }
}

#[test]
fn high_priority_uses_the_service_minimum_nice_when_it_is_higher() {
    for (min_nice_level, nice) in [(-15, HIGH_PRIORITY_NICE), (-5, -5)] {
        let mut host = Fake::desktop();
        host.rtkit = Ok(Limits {
            min_nice_level,
            ..RTKIT_DEFAULTS
        });
        host.realtime_rtkit = refused("rtkit");
        let outcome = raise(&mut host, Previous::Unknown);
        assert_eq!(outcome.method, Some(Method::HighPriority(Service::Rtkit)));
        assert_eq!(outcome.priority, nice);
        assert_eq!(
            host.calls.last(),
            Some(&Call::HighPriority(Service::Rtkit, nice))
        );
    }
}

#[test]
fn nothing_applies_without_services_and_the_reasons_are_kept() {
    let mut host = Fake::desktop();
    host.rtkit = Err("org.freedesktop.RealtimeKit1 not running".into());
    let outcome = raise(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, None);
    assert!(
        !host.calls.iter().any(|c| matches!(
            c,
            Call::RttimeLimit(..) | Call::ArmDemotion | Call::Realtime(..) | Call::HighPriority(..)
        )),
        "{:?}",
        host.calls
    );
    assert_eq!(outcome.reasons.len(), 2, "{:?}", outcome.reasons);
    assert_eq!(outcome.previous(), Previous::Nothing);
}

#[test]
fn a_process_that_found_nothing_does_not_ask_again() {
    let mut host = Fake::desktop();
    let outcome = raise(&mut host, Previous::Nothing);
    assert_eq!(outcome.method, None);
    assert!(host.calls.is_empty(), "{:?}", host.calls);
}

#[test]
fn a_later_thread_goes_straight_to_the_method_that_worked() {
    let mut host = Fake::desktop();
    let first = raise(&mut host, Previous::Unknown);
    assert_eq!(
        first.previous(),
        Previous::Worked(Method::Realtime(Service::Rtkit))
    );
    host.calls.clear();
    let second = raise(&mut host, first.previous());
    assert_eq!(second.method, Some(Method::Realtime(Service::Rtkit)));
    assert_eq!(
        host.calls,
        [
            Call::Limits(Service::Rtkit),
            Call::RttimeLimit(100_000, 200_000),
            Call::ArmDemotion,
            Call::Realtime(Service::Rtkit, 20),
        ]
    );
}

#[test]
fn the_log_line_names_the_method_and_the_reasons() {
    let line = |method, priority, reasons: &[&str]| {
        Outcome {
            method,
            priority,
            reasons: reasons.iter().map(|r| r.to_string()).collect(),
        }
        .log_line()
    };
    assert_eq!(
        line(Some(Method::Direct), 20, &[]),
        "audio thread: real-time priority 20 (SCHED_RR)"
    );
    assert_eq!(
        line(
            Some(Method::Realtime(Service::Rtkit)),
            20,
            &["portal: not running"]
        ),
        "audio thread: real-time priority 20 through rtkit (portal: not running)"
    );
    assert_eq!(
        line(Some(Method::HighPriority(Service::Portal)), -11, &[]),
        "audio thread: high priority, nice -11, through the Realtime portal"
    );
    assert_eq!(
        line(None, 0, &["a", "b"]),
        "audio thread: default priority (a; b)"
    );
}

/// The portal without rtkit behind it (seen on a real desktop): it answers,
/// but reports 0 for every limit. Nothing is requested, and the reasons say
/// why.
#[test]
fn a_service_that_allows_nothing_is_not_asked() {
    let mut host = Fake::desktop();
    host.portal = Ok(Limits::default());
    host.rtkit = Err("org.freedesktop.RealtimeKit1 not activatable".into());
    let outcome = raise(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, None);
    assert!(
        !host.calls.iter().any(|c| matches!(
            c,
            Call::RttimeLimit(..) | Call::ArmDemotion | Call::Realtime(..) | Call::HighPriority(..)
        )),
        "{:?}",
        host.calls
    );
    assert!(
        outcome
            .reasons
            .iter()
            .any(|r| r.contains("no higher priority allowed")),
        "{:?}",
        outcome.reasons
    );
}

/// No graphics-thread request touches real time (#7802): no `RLIMIT_RTPRIO`
/// lookup, no `SCHED_RR`, no CPU-time limit or guard, even where every one
/// would be granted.
fn no_realtime_call(calls: &[Call]) -> bool {
    !calls.iter().any(|c| {
        matches!(
            c,
            Call::RtprioLimit
                | Call::Direct(..)
                | Call::RttimeLimit(..)
                | Call::ArmDemotion
                | Call::Realtime(..)
        )
    })
}

/// #7802: the graphics thread asks rtkit for high priority when the portal
/// is missing, and the log line says what it got and why the portal did not.
#[test]
fn graphics_thread_gets_high_priority_through_rtkit() {
    let mut host = Fake::desktop();
    let outcome = raise_high_priority(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::HighPriority(Service::Rtkit)));
    assert_eq!(outcome.priority, HIGH_PRIORITY_NICE);
    assert_eq!(
        host.calls,
        [
            Call::Limits(Service::Portal),
            Call::Limits(Service::Rtkit),
            Call::HighPriority(Service::Rtkit, HIGH_PRIORITY_NICE),
        ]
    );
    assert_eq!(
        outcome.log_line_for("graphics thread"),
        "graphics thread: high priority, nice -11, through rtkit \
         (the Realtime portal: org.freedesktop.portal.Desktop not running)"
    );
}

#[test]
fn graphics_thread_never_asks_for_real_time() {
    let mut host = Fake::desktop();
    host.rtprio_limit = 99;
    host.direct = Ok(());
    host.portal = Ok(RTKIT_DEFAULTS);
    host.realtime_portal = Ok(());
    host.high_portal = Ok(());
    let outcome = raise_high_priority(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::HighPriority(Service::Portal)));
    assert_eq!(
        host.calls,
        [
            Call::Limits(Service::Portal),
            Call::HighPriority(Service::Portal, HIGH_PRIORITY_NICE),
        ]
    );
    assert!(no_realtime_call(&host.calls), "{:?}", host.calls);
}

#[test]
fn graphics_thread_uses_the_service_minimum_nice_when_it_is_higher() {
    let mut host = Fake::desktop();
    host.rtkit = Ok(Limits {
        min_nice_level: -5,
        ..RTKIT_DEFAULTS
    });
    let outcome = raise_high_priority(&mut host, Previous::Unknown);
    assert_eq!(outcome.priority, -5);
    assert_eq!(
        host.calls.last(),
        Some(&Call::HighPriority(Service::Rtkit, -5))
    );
}

#[test]
fn graphics_thread_falls_back_to_rtkit_when_the_portal_refuses() {
    let mut host = Fake::desktop();
    host.portal = Ok(RTKIT_DEFAULTS);
    let outcome = raise_high_priority(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, Some(Method::HighPriority(Service::Rtkit)));
    assert_eq!(
        outcome.reasons,
        ["the Realtime portal (high priority): portal refused"]
    );
    assert!(no_realtime_call(&host.calls), "{:?}", host.calls);
}

/// The portal without rtkit behind it and no rtkit (this build host): the
/// thread stays at default priority, asks for nothing, and says why.
#[test]
fn graphics_thread_stays_at_default_priority_when_nothing_allows_more() {
    let mut host = Fake::desktop();
    host.portal = Ok(Limits::default());
    host.rtkit = Err("org.freedesktop.RealtimeKit1 not activatable".into());
    let outcome = raise_high_priority(&mut host, Previous::Unknown);
    assert_eq!(outcome.method, None);
    assert_eq!(outcome.previous(), Previous::Nothing);
    assert_eq!(
        host.calls,
        [Call::Limits(Service::Portal), Call::Limits(Service::Rtkit)]
    );
    assert_eq!(
        outcome.log_line_for("graphics thread"),
        "graphics thread: default priority (the Realtime portal: no higher priority allowed; \
         rtkit: org.freedesktop.RealtimeKit1 not activatable)"
    );
}

/// A graphics thread started again (a video reset) asks only the service
/// that granted the first one, and nothing when none did.
#[test]
fn a_later_graphics_thread_reuses_what_the_first_found() {
    let mut host = Fake::desktop();
    let first = raise_high_priority(&mut host, Previous::Unknown);
    host.calls.clear();
    let second = raise_high_priority(&mut host, first.previous());
    assert_eq!(second.method, Some(Method::HighPriority(Service::Rtkit)));
    assert_eq!(
        host.calls,
        [
            Call::Limits(Service::Rtkit),
            Call::HighPriority(Service::Rtkit, HIGH_PRIORITY_NICE),
        ]
    );

    let mut host = Fake::desktop();
    let outcome = raise_high_priority(&mut host, Previous::Nothing);
    assert_eq!(outcome.method, None);
    assert!(host.calls.is_empty(), "{:?}", host.calls);
    assert_eq!(
        outcome.log_line_for("graphics thread"),
        "graphics thread: default priority (no method applied for an earlier graphics thread)"
    );
}

/// #5771: one audio tick is the period; a quarter of it is the computation,
/// half of it the constraint (the values measured in #5458).
#[test]
fn macos_time_constraint_follows_the_audio_tick() {
    assert_eq!(
        time_constraint(48_000),
        TimeConstraint {
            period_ns: 21_333_333,
            computation_ns: 5_333_333,
            constraint_ns: 10_666_666,
        }
    );
    assert_eq!(
        time_constraint(44_100),
        TimeConstraint {
            period_ns: 23_219_954,
            computation_ns: 5_804_988,
            constraint_ns: 11_609_977,
        }
    );
}

/// Apple silicon counts 24 MHz ticks (timebase 125/3), Intel counts
/// nanoseconds (1/1); the policy fields are 32 bits.
#[test]
fn nanoseconds_convert_to_mach_absolute_time() {
    assert_eq!(ns_to_mach_abs(21_333_333, 125, 3), 511_999);
    assert_eq!(ns_to_mach_abs(21_333_333, 1, 1), 21_333_333);
    assert_eq!(ns_to_mach_abs(0, 125, 3), 0);
    assert_eq!(ns_to_mach_abs(u64::MAX, 1, 1), u32::MAX);
    assert_eq!(
        ns_to_mach_abs(1_000, 0, 3),
        u32::MAX,
        "a zero numerator must not divide by zero"
    );
}

struct FakeWorkgroupHost {
    query: Result<u64, String>,
    join: Result<u32, String>,
    left: Vec<(u64, u32)>,
}

impl WorkgroupHost for FakeWorkgroupHost {
    type Handle = u64;
    type Token = u32;

    fn query_default_audio_workgroup(&mut self) -> Result<Self::Handle, String> {
        self.query.clone()
    }

    fn join_workgroup(&mut self, _workgroup: &Self::Handle) -> Result<Self::Token, String> {
        self.join.clone()
    }

    fn leave_workgroup(&mut self, workgroup: &Self::Handle, token: Self::Token) {
        self.left.push((*workgroup, token));
    }
}

#[test]
fn audio_workgroup_joins_when_available_and_leaves_cleanly() {
    let mut host = FakeWorkgroupHost {
        query: Ok(0xCAFE),
        join: Ok(42),
        left: Vec::new(),
    };
    let joined = join_audio_workgroup(&mut host);
    assert_eq!(joined.handle, Some(0xCAFE));
    assert_eq!(joined.token, Some(42));
    assert!(
        joined
            .notice
            .as_deref()
            .is_some_and(|n| n.contains("os_workgroup")),
        "expected workgroup notice, got {:?}",
        joined.notice
    );
    host.leave_workgroup(&joined.handle.unwrap(), joined.token.unwrap());
    assert_eq!(host.left, vec![(0xCAFE, 42)]);
}

#[test]
fn audio_workgroup_handles_unavailable_or_join_failure_gracefully() {
    let mut no_wg = FakeWorkgroupHost {
        query: Err("unavailable".into()),
        join: Ok(1),
        left: Vec::new(),
    };
    let res = join_audio_workgroup(&mut no_wg);
    assert_eq!(res.handle, None);
    assert_eq!(res.token, None);

    let mut bad_join = FakeWorkgroupHost {
        query: Ok(0xBEEF),
        join: Err("denied".into()),
        left: Vec::new(),
    };
    let res2 = join_audio_workgroup(&mut bad_join);
    assert_eq!(res2.handle, None);
    assert_eq!(res2.token, None);
    assert!(
        res2.notice.as_deref().is_some_and(|n| n.contains("denied")),
        "expected failure notice, got {:?}",
        res2.notice
    );
}
