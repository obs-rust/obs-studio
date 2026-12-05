//! Tier 3 parity: the `StopPlan` of `obs_output::output_stop::plan` and the
//! hidden `obs_output_stop_plan` shim against the oracle, the unchanged
//! `libobs/obs-output-stop.c.h` compiled with its functions renamed
//! (`obs_c_oracle::output_stop`).
//!
//! Every comparison is exact, on all three sides: the full 2^10 input matrix
//! and proptests over full-range bit words. The C reference plan is the same
//! branch plan the C build uses, so this is the differential over #3739 and
//! #3799's decisions.

use obs_c_oracle::output_stop::{OracleOutputStopPlan, oracle_obs_output_stop_plan};
use obs_output::ffi::output_stop::{ObsOutputStopPlan, obs_output_stop_plan};
use obs_output::output_stop::{StopPlan, plan};
use proptest::prelude::*;

/// The plan flattened to the C struct's fields.
fn from_plan(plan: StopPlan) -> (bool, bool, bool, bool, bool) {
    match plan {
        StopPlan::Refuse => (true, false, false, false, false),
        StopPlan::Stop {
            end_delay,
            call_stop,
            end_capture,
            reconnect_finish,
        } => (false, end_delay, call_stop, end_capture, reconnect_finish),
    }
}

/// The hidden shim's struct as a tuple.
fn from_shim(plan: ObsOutputStopPlan) -> (bool, bool, bool, bool, bool) {
    (
        plan.refuse,
        plan.end_delay,
        plan.call_stop,
        plan.end_capture,
        plan.reconnect_finish,
    )
}

/// The oracle's struct as a tuple.
fn from_oracle(plan: OracleOutputStopPlan) -> (bool, bool, bool, bool, bool) {
    (
        plan.refuse,
        plan.end_delay,
        plan.call_stop,
        plan.end_capture,
        plan.reconnect_finish,
    )
}

#[allow(clippy::too_many_arguments)]
fn check(
    stopping: bool,
    force: bool,
    active: bool,
    data_active: bool,
    delay_active: bool,
    delay_capturing: bool,
    delivered_packet: bool,
    was_reconnecting: bool,
    stop_encoded: bool,
    has_context_data: bool,
) -> (bool, bool, bool, bool, bool) {
    let rust = from_plan(plan(
        stopping,
        force,
        active,
        data_active,
        delay_active,
        delay_capturing,
        delivered_packet,
        was_reconnecting,
        stop_encoded,
        has_context_data,
    ));
    let shim = from_shim(obs_output_stop_plan(
        stopping,
        force,
        active,
        data_active,
        delay_active,
        delay_capturing,
        delivered_packet,
        was_reconnecting,
        stop_encoded,
        has_context_data,
    ));
    // SAFETY: the oracle takes and returns plain values.
    let oracle = from_oracle(unsafe {
        oracle_obs_output_stop_plan(
            stopping,
            force,
            active,
            data_active,
            delay_active,
            delay_capturing,
            delivered_packet,
            was_reconnecting,
            stop_encoded,
            has_context_data,
        )
    });
    assert_eq!(
        rust, oracle,
        "rust vs C: stopping={stopping} force={force} active={active} \
         data_active={data_active} delay_active={delay_active} \
         delay_capturing={delay_capturing} delivered_packet={delivered_packet} \
         was_reconnecting={was_reconnecting} stop_encoded={stop_encoded} \
         has_context_data={has_context_data}"
    );
    assert_eq!(shim, oracle, "shim vs C");
    rust
}

#[test]
fn plan_matches_c_over_the_full_matrix() {
    for bits in 0..1024u32 {
        let bit = |n: u32| bits & (1 << n) != 0;
        check(
            bit(0), // stopping
            bit(1), // force
            bit(2), // active
            bit(3), // data_active
            bit(4), // delay_active
            bit(5), // delay_capturing
            bit(6), // delivered_packet
            bit(7), // was_reconnecting
            bit(8), // stop_encoded
            bit(9), // has_context_data
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 4096,
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    #[test]
    fn plan_matches_c(bits in any::<u32>()) {
        let bit = |n: u32| bits & (1 << n) != 0;
        check(
            bit(0),
            bit(1),
            bit(2),
            bit(3),
            bit(4),
            bit(5),
            bit(6),
            bit(7),
            bit(8),
            bit(9),
        );
    }
}
