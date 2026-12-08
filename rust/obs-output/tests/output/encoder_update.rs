//! Tier 1 for `obs_output::encoder_update` (#6329): the cases of
//! `test/cmocka/test_encoder_update.c` on a model encoder (a NULL encoder;
//! settings only without codec data or an update callback; an inactive
//! encoder's immediate update; an active ungrouped encoder's deferral; an
//! active grouped encoder's first, pending and completed requests; a
//! callback that updates the same encoder again), plus the order of every
//! read and write.
use obs_output::encoder_group_reconfig::Group as Reconfig;
use obs_output::encoder_update::{Encoder, update};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Apply,
    HasData,
    HasUpdate,
    Active,
    Callback,
    LoadGroup,
    RequestReconfigure,
    LockGroup,
    GetReconfig,
    GroupEncoders,
    LastHandled,
    SetReconfig,
    UnlockGroup,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    encoders: usize,
    reconfig: Reconfig,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    /// The stored settings' "bitrate".
    bitrate: i64,
    /// The incoming settings' "bitrate"; `None` is NULL settings.
    incoming: Option<i64>,
    data: bool,
    has_update: bool,
    active: bool,
    group: Option<Group>,
    loaded: bool,
    group_held: bool,
    reconfigure_requested: bool,
    last_handled: u64,
    /// The bitrate each callback saw.
    seen: Vec<i64>,
    /// The callback updates the encoder again with 3000, once.
    reenter: bool,
    calls: Vec<Call>,
}

impl Model {
    fn new() -> Self {
        Self {
            bitrate: 1000,
            incoming: Some(2000),
            data: true,
            has_update: true,
            active: false,
            group: None,
            loaded: false,
            group_held: false,
            reconfigure_requested: false,
            last_handled: 0,
            seen: Vec::new(),
            reenter: false,
            calls: Vec::new(),
        }
    }

    fn with_group(mut self, encoders: usize, reconfig: Reconfig) -> Self {
        self.group = Some(Group { encoders, reconfig });
        self
    }

    fn held_group(&mut self) -> &mut Group {
        assert!(self.loaded && self.group_held, "group used unlocked");
        self.group.as_mut().expect("loaded group")
    }

    fn run(&mut self, incoming: Option<i64>) {
        self.incoming = incoming;
        update(Some(self), |_| panic!("a live encoder logs nothing"));
        assert!(!self.group_held, "group left locked");
    }
}

impl Encoder for Model {
    fn apply_settings(&mut self) {
        self.calls.push(Call::Apply);
        if let Some(bitrate) = self.incoming {
            self.bitrate = bitrate;
        }
    }
    fn has_data(&mut self) -> bool {
        self.calls.push(Call::HasData);
        self.data
    }
    fn has_update(&mut self) -> bool {
        self.calls.push(Call::HasUpdate);
        self.has_update
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn call_update(&mut self) {
        self.calls.push(Call::Callback);
        assert!(
            self.data && self.has_update,
            "callback without data or update"
        );
        self.seen.push(self.bitrate);
        if self.reenter {
            self.reenter = false;
            self.run(Some(3000));
        }
    }
    fn load_group(&mut self) -> bool {
        self.calls.push(Call::LoadGroup);
        self.loaded = self.group.is_some();
        self.loaded
    }
    fn request_reconfigure(&mut self) {
        self.calls.push(Call::RequestReconfigure);
        self.reconfigure_requested = true;
    }
    fn lock_group(&mut self) {
        self.calls.push(Call::LockGroup);
        assert!(
            self.loaded && !self.group_held,
            "lock without a group or twice"
        );
        self.group_held = true;
    }
    fn group_reconfig(&mut self) -> Reconfig {
        self.calls.push(Call::GetReconfig);
        self.held_group().reconfig
    }
    fn group_encoders(&mut self) -> usize {
        self.calls.push(Call::GroupEncoders);
        self.held_group().encoders
    }
    fn last_handled_reconfigure_request(&mut self) -> u64 {
        self.calls.push(Call::LastHandled);
        assert!(self.group_held, "read outside the group mutex");
        self.last_handled
    }
    fn set_group_reconfig(&mut self, reconfig: &Reconfig) {
        self.calls.push(Call::SetReconfig);
        self.held_group().reconfig = *reconfig;
    }
    fn unlock_group(&mut self) {
        self.calls.push(Call::UnlockGroup);
        assert!(self.group_held, "unlock without lock");
        self.group_held = false;
    }
}

const GROUPED: [Call; 11] = [
    Call::Apply,
    Call::HasData,
    Call::HasUpdate,
    Call::Active,
    Call::LoadGroup,
    Call::LockGroup,
    Call::GetReconfig,
    Call::GroupEncoders,
    Call::LastHandled,
    Call::SetReconfig,
    Call::UnlockGroup,
];

fn grouped_reconfig(request: u64, updated: u32, reconfigured: u32, again: bool) -> Reconfig {
    Reconfig {
        reconfigure_request: request,
        next_pts: 456,
        encoders_updated_next_pts: updated,
        encoders_reconfigured: reconfigured,
        reconfigure_again: again,
    }
}

#[test]
fn null_encoder_logs_and_does_nothing() {
    let mut logged = Vec::new();
    update(None::<&mut Model>, |name| logged.push(name.to_owned()));
    assert_eq!(logged, [c"obs_encoder_update".to_owned()]);
}

#[test]
fn settings_only_without_codec_data() {
    let reconfig = grouped_reconfig(0, 0, 0, false);
    let mut model = Model::new().with_group(2, reconfig);
    model.data = false;
    model.active = true;
    model.run(Some(2000));
    assert_eq!(model.bitrate, 2000);
    assert_eq!(model.calls, [Call::Apply, Call::HasData]);
    model.run(None);
    assert_eq!(model.bitrate, 2000);
    assert!(model.seen.is_empty());
    assert!(!model.reconfigure_requested);
    assert_eq!(model.group.as_ref().map(|g| g.reconfig), Some(reconfig));
}

#[test]
fn settings_only_without_update_callback() {
    let reconfig = grouped_reconfig(0, 0, 0, false);
    let mut model = Model::new().with_group(2, reconfig);
    model.has_update = false;
    model.active = true;
    model.run(Some(2000));
    assert_eq!(model.bitrate, 2000);
    assert_eq!(model.calls, [Call::Apply, Call::HasData, Call::HasUpdate]);
    assert!(model.seen.is_empty());
    assert!(!model.reconfigure_requested);
    assert_eq!(model.group.as_ref().map(|g| g.reconfig), Some(reconfig));
}

#[test]
fn inactive_calls_at_once_and_keeps_pending_state() {
    let reconfig = grouped_reconfig(0, 0, 0, false);
    let mut model = Model::new().with_group(2, reconfig);
    model.reconfigure_requested = true;
    model.run(Some(2000));
    assert_eq!(
        model.calls,
        [
            Call::Apply,
            Call::HasData,
            Call::HasUpdate,
            Call::Active,
            Call::Callback
        ]
    );
    assert_eq!(model.seen, [2000]);
    // An earlier pending request stays set even though this update was
    // immediate, and the group is never read.
    assert!(model.reconfigure_requested);
    assert_eq!(model.group.as_ref().map(|g| g.reconfig), Some(reconfig));
    model.run(None);
    assert_eq!(model.seen, [2000, 2000]);
}

#[test]
fn active_ungrouped_defers_and_coalesces() {
    let mut model = Model::new();
    model.active = true;
    model.run(Some(2000));
    assert!(model.reconfigure_requested);
    model.run(Some(2500));
    assert!(model.reconfigure_requested);
    assert_eq!(model.bitrate, 2500);
    assert!(model.seen.is_empty());
    let once = [
        Call::Apply,
        Call::HasData,
        Call::HasUpdate,
        Call::Active,
        Call::LoadGroup,
        Call::RequestReconfigure,
    ];
    assert_eq!(model.calls, [once, once].concat());
}

#[test]
fn active_group_first_request() {
    let mut model = Model::new().with_group(2, grouped_reconfig(0, 1, 1, true));
    model.active = true;
    model.run(Some(2000));
    assert_eq!(model.calls, GROUPED);
    assert_eq!(
        model.group.as_ref().map(|g| g.reconfig),
        Some(grouped_reconfig(1, 0, 0, false))
    );
    assert_eq!(model.last_handled, 0);
    assert!(!model.reconfigure_requested);
    assert!(model.seen.is_empty());
}

#[test]
fn active_group_pending_then_completed() {
    let mut model = Model::new().with_group(2, grouped_reconfig(4, 2, 1, false));
    model.active = true;
    model.last_handled = 3;
    model.run(Some(2000));
    // Another encoder has yet to apply request 4, and this one has not
    // either: nothing changes.
    assert_eq!(
        model.group.as_ref().map(|g| g.reconfig),
        Some(grouped_reconfig(4, 2, 1, false))
    );

    model.last_handled = 4;
    model.run(Some(2100));
    // This one applied request 4 already: it asks for another round.
    assert_eq!(
        model.group.as_ref().map(|g| g.reconfig),
        Some(grouped_reconfig(4, 2, 1, true))
    );

    if let Some(group) = model.group.as_mut() {
        group.reconfig.encoders_reconfigured = 2;
    }
    model.run(Some(2200));
    // Every encoder applied request 4: a new request starts.
    assert_eq!(
        model.group.as_ref().map(|g| g.reconfig),
        Some(grouped_reconfig(5, 0, 0, false))
    );
    assert_eq!(model.last_handled, 4);
    assert!(!model.reconfigure_requested);
    assert!(model.seen.is_empty());
    assert_eq!(model.calls, [GROUPED, GROUPED, GROUPED].concat());
}

#[test]
fn inactive_callback_can_reenter() {
    let mut model = Model::new();
    model.reenter = true;
    model.run(Some(2000));
    // The outer callback saw 2000 and updated with 3000, whose own callback
    // saw 3000; nothing of the encoder was held across the callback.
    assert_eq!(model.seen, [2000, 3000]);
    assert_eq!(model.bitrate, 3000);
    assert!(!model.reconfigure_requested);
    let once = [
        Call::Apply,
        Call::HasData,
        Call::HasUpdate,
        Call::Active,
        Call::Callback,
    ];
    assert_eq!(model.calls, [once, once].concat());
}
