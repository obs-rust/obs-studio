//! Tier 1 for `obs_output::output_set_service` (#6210): the cases of
//! `test/cmocka/test_output_set_service.c` on a model output, plus the order
//! of every read and write.
use core::ffi::CStr;
use obs_output::output_set_service::{Output, SET_SERVICE, set_service};

/// An output: 0 is the one the call is made on.
type Out = u8;
/// A service: its index into [`Model::services`].
type Svc = u8;

#[derive(Clone, Debug, PartialEq, Eq)]
enum Call {
    Valid(&'static CStr),
    FlagService(&'static CStr),
    Active,
    ServiceActive(Svc),
    Former(Svc),
    Detach(Out),
    StoreService(Svc),
    LinkService(Svc),
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ServiceState {
    active: bool,
    output: Option<Out>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Model {
    null: bool,
    flag: bool,
    active: bool,
    /// Each output's `service`.
    outputs: [Option<Svc>; 3],
    services: [ServiceState; 3],
    calls: Vec<Call>,
}

impl Model {
    fn new() -> Self {
        let free = ServiceState {
            active: false,
            output: None,
        };
        Self {
            null: false,
            flag: true,
            active: false,
            outputs: [None; 3],
            services: [free.clone(), free.clone(), free],
            calls: Vec::new(),
        }
    }

    fn link(&mut self, output: Out, service: Svc) {
        self.outputs[usize::from(output)] = Some(service);
        self.services[usize::from(service)].output = Some(output);
    }

    fn take_calls(&mut self) -> Vec<Call> {
        core::mem::take(&mut self.calls)
    }

    fn links(&self) -> ([Option<Svc>; 3], [Option<Out>; 3]) {
        (self.outputs, self.services.clone().map(|s| s.output))
    }
}

impl Output for Model {
    type Service = Svc;
    type Former = Out;

    fn valid(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::Valid(func));
        !self.null
    }
    fn flag_service(&mut self, func: &'static CStr) -> bool {
        self.calls.push(Call::FlagService(func));
        self.flag
    }
    fn active(&mut self) -> bool {
        self.calls.push(Call::Active);
        self.active
    }
    fn service_active(&mut self, service: Svc) -> bool {
        self.calls.push(Call::ServiceActive(service));
        self.services[usize::from(service)].active
    }
    fn former(&mut self, service: Svc) -> Option<Out> {
        self.calls.push(Call::Former(service));
        self.services[usize::from(service)].output
    }
    fn detach(&mut self, former: Out) {
        self.calls.push(Call::Detach(former));
        self.outputs[usize::from(former)] = None;
    }
    fn store_service(&mut self, service: Svc) {
        self.calls.push(Call::StoreService(service));
        self.outputs[0] = Some(service);
    }
    fn link_service(&mut self, service: Svc) {
        self.calls.push(Call::LinkService(service));
        self.services[usize::from(service)].output = Some(0);
    }
}

#[test]
fn a_null_output_stops_at_its_check() {
    let mut m = Model::new();
    m.null = true;
    set_service(&mut m, Some(1));
    assert_eq!(m.take_calls(), [Call::Valid(SET_SERVICE)]);
    set_service(&mut m, None);
    assert_eq!(m.take_calls(), [Call::Valid(SET_SERVICE)]);
}

#[test]
fn every_refusal_leaves_the_links_alone() {
    // The flag is checked (and warns) first, then the output's active state,
    // then a NULL service, then the service's active state; each refusal
    // stops before the next check. A NULL service never clears a link.
    for flag in [false, true] {
        for active in [false, true] {
            for service_active in [false, true] {
                for missing in [false, true] {
                    if flag && !active && !service_active && !missing {
                        continue;
                    }
                    let mut m = Model::new();
                    m.flag = flag;
                    m.active = active;
                    m.link(0, 0);
                    m.link(1, 1);
                    m.services[1].active = service_active;
                    let before = m.links();
                    set_service(&mut m, (!missing).then_some(1));
                    assert_eq!(m.links(), before);

                    let mut expected =
                        vec![Call::Valid(SET_SERVICE), Call::FlagService(SET_SERVICE)];
                    if flag {
                        expected.push(Call::Active);
                        if !active && !missing {
                            expected.push(Call::ServiceActive(1));
                        }
                    }
                    assert_eq!(
                        m.take_calls(),
                        expected,
                        "flag {flag} active {active} service_active {service_active} missing {missing}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_free_service_links_both_ways() {
    let mut m = Model::new();
    set_service(&mut m, Some(1));
    assert_eq!(
        m.take_calls(),
        [
            Call::Valid(SET_SERVICE),
            Call::FlagService(SET_SERVICE),
            Call::Active,
            Call::ServiceActive(1),
            Call::Former(1),
            Call::StoreService(1),
            Call::LinkService(1),
        ]
    );
    assert_eq!(m.outputs[0], Some(1));
    assert_eq!(m.services[1].output, Some(0));
}

#[test]
fn repeating_the_same_service_detaches_and_relinks_it() {
    let mut m = Model::new();
    m.link(0, 1);
    set_service(&mut m, Some(1));
    assert_eq!(
        m.take_calls()[4..],
        [
            Call::Former(1),
            Call::Detach(0),
            Call::StoreService(1),
            Call::LinkService(1),
        ]
    );
    assert_eq!(m.links(), ([Some(1), None, None], [None, Some(0), None]));
}

#[test]
fn a_service_taken_from_another_output_detaches_it_first() {
    let mut m = Model::new();
    m.link(2, 1);
    set_service(&mut m, Some(1));
    assert_eq!(
        m.take_calls()[4..],
        [
            Call::Former(1),
            Call::Detach(2),
            Call::StoreService(1),
            Call::LinkService(1),
        ]
    );
    assert_eq!(m.outputs, [Some(1), None, None]);
    assert_eq!(m.services[1].output, Some(0));
}

#[test]
fn replacing_a_service_keeps_the_former_services_reverse_link() {
    let mut m = Model::new();
    m.link(0, 0);
    set_service(&mut m, Some(1));
    assert_eq!(m.outputs[0], Some(1));
    assert_eq!(m.services[1].output, Some(0));
    // Characterized, not endorsed: service 0 still names output 0.
    assert_eq!(m.services[0].output, Some(0));
    assert!(!m.calls.contains(&Call::Detach(0)));
}
