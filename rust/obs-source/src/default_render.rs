//! `obs_source_default_render()` (`obs.h`, `EXPORT`): draws a source with
//! the core's default effect and its `"Draw"` technique.
//!
//! The main render path calls it for sources without
//! `OBS_SOURCE_CUSTOM_DRAW`, the filter skips and filter begins call it for
//! their target, and filter plugins call it through the C ABI. Everything it
//! reads and draws stays C and is reached through [`DefaultRender`], one C
//! step per method: the source's data check, the core's default effect, the
//! technique lookup, the technique and pass begins and ends, and the
//! source's own render.
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::unreachable
)]

/// What the default render reads and draws, each method one C step.
pub trait DefaultRender {
    /// A source as the C passes it.
    type Source: Copy;
    /// A `gs_effect_t *` (possibly NULL; only the C dereferences it).
    type Effect: Copy;
    /// A `gs_technique_t *` (possibly NULL; only the C dereferences it).
    type Technique: Copy;

    /// `source->context.data != NULL`.
    fn has_data(&mut self, source: Self::Source) -> bool;
    /// `obs->video.default_effect`.
    fn default_effect(&mut self) -> Self::Effect;
    /// `gs_effect_get_technique(effect, "Draw")`.
    fn draw_technique(&mut self, effect: Self::Effect) -> Self::Technique;
    /// `gs_technique_begin(tech)`: the number of passes.
    fn technique_begin(&mut self, tech: Self::Technique) -> usize;
    /// `gs_technique_begin_pass(tech, pass)` (its result is not used).
    fn begin_pass(&mut self, tech: Self::Technique, pass: usize);
    /// `source_render(source, effect)`, the static draw of `obs-source.c.h`.
    fn source_render(&mut self, source: Self::Source, effect: Self::Effect);
    /// `gs_technique_end_pass(tech)`.
    fn end_pass(&mut self, tech: Self::Technique);
    /// `gs_technique_end(tech)`.
    fn technique_end(&mut self, tech: Self::Technique);
}

/// `obs_source_default_render(source)`: nothing for a source without data
/// (its create failed, or it is being destroyed). Otherwise the default
/// effect is read, its `"Draw"` technique looked up and begun once; for each
/// of its passes the pass begins, the source renders with the effect and
/// the pass ends; then the technique ends, also when it had no passes.
pub fn default_render<R: DefaultRender>(r: &mut R, source: R::Source) {
    if !r.has_data(source) {
        return;
    }
    let effect = r.default_effect();
    let tech = r.draw_technique(effect);
    let passes = r.technique_begin(tech);
    for pass in 0..passes {
        r.begin_pass(tech, pass);
        r.source_render(source, effect);
        r.end_pass(tech);
    }
    r.technique_end(tech);
}
