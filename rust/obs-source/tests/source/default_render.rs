//! Tier 1 for `obs_source_default_render()`: the cases of
//! test_source_default_render.c on a model that records every read and
//! draw in order, plus every pass count up to a few and a proptest.
use obs_source::default_render::{DefaultRender, default_render};
use proptest::prelude::*;

const SOURCE: u8 = 7;
const EFFECT: u8 = 3;
const TECH: u8 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    HasData(u8),
    Effect,
    Technique(Option<u8>),
    Begin(Option<u8>),
    BeginPass(Option<u8>, usize),
    Render(u8, Option<u8>),
    EndPass(Option<u8>),
    End(Option<u8>),
}

struct Model {
    data: bool,
    effect: Option<u8>,
    tech: Option<u8>,
    passes: usize,
    steps: Vec<Step>,
}

impl Model {
    /// A source with data, the default effect with a one-pass "Draw".
    fn new() -> Self {
        Self {
            data: true,
            effect: Some(EFFECT),
            tech: Some(TECH),
            passes: 1,
            steps: Vec::new(),
        }
    }

    fn run(mut self) -> Vec<Step> {
        default_render(&mut self, SOURCE);
        self.steps
    }
}

impl DefaultRender for Model {
    type Source = u8;
    type Effect = Option<u8>;
    type Technique = Option<u8>;

    fn has_data(&mut self, source: u8) -> bool {
        self.steps.push(Step::HasData(source));
        self.data
    }
    fn default_effect(&mut self) -> Option<u8> {
        self.steps.push(Step::Effect);
        self.effect
    }
    fn draw_technique(&mut self, effect: Option<u8>) -> Option<u8> {
        self.steps.push(Step::Technique(effect));
        effect.and(self.tech)
    }
    fn technique_begin(&mut self, tech: Option<u8>) -> usize {
        self.steps.push(Step::Begin(tech));
        if tech.is_some() { self.passes } else { 0 }
    }
    fn begin_pass(&mut self, tech: Option<u8>, pass: usize) {
        self.steps.push(Step::BeginPass(tech, pass));
    }
    fn source_render(&mut self, source: u8, effect: Option<u8>) {
        self.steps.push(Step::Render(source, effect));
    }
    fn end_pass(&mut self, tech: Option<u8>) {
        self.steps.push(Step::EndPass(tech));
    }
    fn technique_end(&mut self, tech: Option<u8>) {
        self.steps.push(Step::End(tech));
    }
}

/// The steps the C takes for `passes` passes of a found technique.
fn expected(passes: usize) -> Vec<Step> {
    let tech = Some(TECH);
    let mut steps = vec![
        Step::HasData(SOURCE),
        Step::Effect,
        Step::Technique(Some(EFFECT)),
        Step::Begin(tech),
    ];
    for pass in 0..passes {
        steps.push(Step::BeginPass(tech, pass));
        steps.push(Step::Render(SOURCE, Some(EFFECT)));
        steps.push(Step::EndPass(tech));
    }
    steps.push(Step::End(tech));
    steps
}

// test_source_default_render.c, draws_with_default_effect: one pass, drawn
// once with the default effect, the technique ended after.
#[test]
fn draws_once_with_the_default_effect() {
    assert_eq!(Model::new().run(), expected(1));
}

// test_source_default_render.c, skips_source_without_data: the data check
// only; no effect read, no technique begun or ended.
#[test]
fn skips_a_source_without_data() {
    let mut m = Model::new();
    m.data = false;
    assert_eq!(m.run(), [Step::HasData(SOURCE)]);
}

// Zero passes still begin and end the technique.
#[test]
fn zero_passes_begin_and_end_the_technique() {
    let mut m = Model::new();
    m.passes = 0;
    assert_eq!(m.run(), expected(0));
}

// Each pass begins, draws and ends in turn, with its own index.
#[test]
fn every_pass_draws_in_order() {
    for passes in 0..=4 {
        let mut m = Model::new();
        m.passes = passes;
        assert_eq!(m.run(), expected(passes), "{passes} passes");
    }
}

// No default effect (before the core's effects load): the NULL effect is
// still handed to the technique lookup, and the NULL technique to begin and
// end, as the C does; nothing is drawn.
#[test]
fn a_missing_effect_is_passed_through() {
    let mut m = Model::new();
    m.effect = None;
    assert_eq!(
        m.run(),
        [
            Step::HasData(SOURCE),
            Step::Effect,
            Step::Technique(None),
            Step::Begin(None),
            Step::End(None),
        ]
    );
}

proptest! {
    #![proptest_config(ProptestConfig { failure_persistence: None, ..ProptestConfig::default() })]
    #[test]
    fn steps_follow_the_c(data: bool, effect: bool, tech: bool, passes in 0usize..16) {
        let mut m = Model::new();
        m.data = data;
        m.effect = effect.then_some(EFFECT);
        m.tech = tech.then_some(TECH);
        m.passes = passes;
        let steps = m.run();
        if !data {
            prop_assert_eq!(steps, vec![Step::HasData(SOURCE)]);
        } else {
            let found = (effect && tech).then_some(TECH);
            let drawn = if found.is_some() { passes } else { 0 };
            let mut want = vec![
                Step::HasData(SOURCE),
                Step::Effect,
                Step::Technique(effect.then_some(EFFECT)),
                Step::Begin(found),
            ];
            for pass in 0..drawn {
                want.push(Step::BeginPass(found, pass));
                want.push(Step::Render(SOURCE, effect.then_some(EFFECT)));
                want.push(Step::EndPass(found));
            }
            want.push(Step::End(found));
            prop_assert_eq!(steps, want);
        }
    }
}
