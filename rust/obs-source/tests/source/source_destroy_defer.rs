//! Tier 1: `obs_source_destroy_defer()` over a recording model of the
//! context wait, the destroy signals, the type's destroy, the log line, the
//! monitor and hotkeys, the cached frames, the textures in the graphics
//! context, the audio buffers, the transition, the lists, the mutexes, the
//! private settings, the context, the owned ids and the source itself,
//! without FFI or unsafe code.
use obs_source::source_destroy_defer::{
    MAX_AUDIO_CHANNELS, MAX_AV_PLANES, OBS_SOURCE_TYPE_TRANSITION, SourceDestroyDefer,
    destroy_defer,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Event {
    ContextWait,
    SignalDestroy,
    HasData,
    TypeDestroy,
    ClearData,
    LogDestroyed,
    MonitorDestroy,
    UnregisterPushToTalk,
    UnregisterPushToMute,
    UnregisterMutePair,
    UnregisterMonitorPair,
    CacheNum,
    DecrefFrame(usize),
    EnterGraphics,
    HasAsyncTexrender,
    DestroyAsyncTexrender,
    HasAsyncPrevTexrender,
    DestroyAsyncPrevTexrender,
    DestroyAsyncTexture(usize),
    DestroyAsyncPrevTexture(usize),
    HasFilterTexrender,
    DestroyFilterTexrender,
    HasColorSpaceTexrender,
    DestroyColorSpaceTexrender,
    LeaveGraphics,
    FreeAudioData(usize),
    FreeAudioInput(usize),
    DestroyResampler,
    FreeAudioOutput,
    FreeAudioMix,
    DestroyPreloadFrame,
    Type,
    TransitionFree,
    FreeAudioActions,
    FreeAudioCbList,
    FreeCaptionCbList,
    FreeAsyncCache,
    FreeAsyncFrames,
    FreeFilters,
    FreeMediaActions,
    DestroyFilterMutex,
    DestroyAudioActionsMutex,
    DestroyAudioBufMutex,
    DestroyAudioCbMutex,
    DestroyAudioMutex,
    DestroyCaptionCbMutex,
    DestroyAsyncMutex,
    DestroyMediaActionsMutex,
    DestroySettingsMutex,
    ReleasePrivateSettings,
    ContextDataFree,
    OwnsInfoId,
    FreeInfoId,
    FreeUnversionedId,
    FreeSource,
}

use Event::*;

/// A change the n-th event (from 1) makes to what the source reads.
#[derive(Clone, Copy, Debug, Default)]
struct Change {
    at: usize,
    data: Option<bool>,
    cache: Option<usize>,
    texrenders: Option<[bool; 4]>,
    source_type: Option<u32>,
    owns_info_id: Option<bool>,
}

/// One source in its deferred destroy: what it reads, whether the graphics
/// context is entered, whether the source is freed, and every event.
#[derive(Clone, Debug)]
struct Model {
    data: bool,
    cache: usize,
    /// async, previous async, filter, colour space.
    texrenders: [bool; 4],
    source_type: u32,
    owns_info_id: bool,
    changes: Vec<Change>,
    in_graphics: bool,
    freed: bool,
    events: Vec<Event>,
}

impl Model {
    fn new() -> Self {
        Self {
            data: true,
            cache: 0,
            texrenders: [false; 4],
            source_type: 0,
            owns_info_id: false,
            changes: Vec::new(),
            in_graphics: false,
            freed: false,
            events: Vec::new(),
        }
    }

    fn push(&mut self, event: Event) {
        assert!(!self.freed, "{event:?} after the source was freed");
        self.events.push(event);
        let at = self.events.len();
        for change in self.changes.clone() {
            if change.at != at {
                continue;
            }
            if let Some(data) = change.data {
                self.data = data;
            }
            if let Some(cache) = change.cache {
                self.cache = cache;
            }
            if let Some(texrenders) = change.texrenders {
                self.texrenders = texrenders;
            }
            if let Some(source_type) = change.source_type {
                self.source_type = source_type;
            }
            if let Some(owns_info_id) = change.owns_info_id {
                self.owns_info_id = owns_info_id;
            }
        }
    }

    /// Outside the graphics context.
    fn outside(&mut self, event: Event) {
        assert!(!self.in_graphics, "{event:?} in the graphics context");
        self.push(event);
    }

    /// A texture or texrender access: only in the graphics context.
    fn graphics(&mut self, event: Event) {
        assert!(self.in_graphics, "{event:?} outside the graphics context");
        self.push(event);
    }

    fn count(&self, event: Event) -> usize {
        self.events.iter().filter(|seen| **seen == event).count()
    }

    fn position(&self, event: Event) -> usize {
        self.events
            .iter()
            .position(|seen| *seen == event)
            .unwrap_or_else(|| panic!("{event:?} missing from {:?}", self.events))
    }
}

impl SourceDestroyDefer for Model {
    fn context_wait(&mut self) {
        self.outside(ContextWait);
    }
    fn signal_destroy(&mut self) {
        self.outside(SignalDestroy);
    }
    fn has_data(&mut self) -> bool {
        let data = self.data;
        self.outside(HasData);
        data
    }
    fn type_destroy(&mut self) {
        assert!(self.data, "the type's destroy without data");
        self.outside(TypeDestroy);
    }
    fn clear_data(&mut self) {
        self.data = false;
        self.outside(ClearData);
    }
    fn log_destroyed(&mut self) {
        self.outside(LogDestroyed);
    }
    fn monitor_destroy(&mut self) {
        self.outside(MonitorDestroy);
    }
    fn unregister_push_to_talk(&mut self) {
        self.outside(UnregisterPushToTalk);
    }
    fn unregister_push_to_mute(&mut self) {
        self.outside(UnregisterPushToMute);
    }
    fn unregister_mute_pair(&mut self) {
        self.outside(UnregisterMutePair);
    }
    fn unregister_monitor_pair(&mut self) {
        self.outside(UnregisterMonitorPair);
    }
    fn async_cache_num(&mut self) -> usize {
        let cache = self.cache;
        self.outside(CacheNum);
        cache
    }
    fn decref_cached_frame(&mut self, index: usize) {
        assert!(index < self.cache, "frame {index} of {}", self.cache);
        self.outside(DecrefFrame(index));
    }
    fn enter_graphics(&mut self) {
        self.outside(EnterGraphics);
        self.in_graphics = true;
    }
    fn has_async_texrender(&mut self) -> bool {
        let set = self.texrenders[0];
        self.graphics(HasAsyncTexrender);
        set
    }
    fn destroy_async_texrender(&mut self) {
        assert!(self.texrenders[0]);
        self.graphics(DestroyAsyncTexrender);
    }
    fn has_async_prev_texrender(&mut self) -> bool {
        let set = self.texrenders[1];
        self.graphics(HasAsyncPrevTexrender);
        set
    }
    fn destroy_async_prev_texrender(&mut self) {
        assert!(self.texrenders[1]);
        self.graphics(DestroyAsyncPrevTexrender);
    }
    fn destroy_async_texture(&mut self, plane: usize) {
        assert!(plane < MAX_AV_PLANES);
        self.graphics(DestroyAsyncTexture(plane));
    }
    fn destroy_async_prev_texture(&mut self, plane: usize) {
        assert!(plane < MAX_AV_PLANES);
        self.graphics(DestroyAsyncPrevTexture(plane));
    }
    fn has_filter_texrender(&mut self) -> bool {
        let set = self.texrenders[2];
        self.graphics(HasFilterTexrender);
        set
    }
    fn destroy_filter_texrender(&mut self) {
        assert!(self.texrenders[2]);
        self.graphics(DestroyFilterTexrender);
    }
    fn has_color_space_texrender(&mut self) -> bool {
        let set = self.texrenders[3];
        self.graphics(HasColorSpaceTexrender);
        set
    }
    fn destroy_color_space_texrender(&mut self) {
        assert!(self.texrenders[3]);
        self.graphics(DestroyColorSpaceTexrender);
    }
    fn leave_graphics(&mut self) {
        self.graphics(LeaveGraphics);
        self.in_graphics = false;
    }
    fn free_audio_data(&mut self, plane: usize) {
        assert!(plane < MAX_AV_PLANES);
        self.outside(FreeAudioData(plane));
    }
    fn free_audio_input(&mut self, channel: usize) {
        assert!(channel < MAX_AUDIO_CHANNELS);
        self.outside(FreeAudioInput(channel));
    }
    fn destroy_resampler(&mut self) {
        self.outside(DestroyResampler);
    }
    fn free_audio_output(&mut self) {
        self.outside(FreeAudioOutput);
    }
    fn free_audio_mix(&mut self) {
        self.outside(FreeAudioMix);
    }
    fn destroy_preload_frame(&mut self) {
        self.outside(DestroyPreloadFrame);
    }
    fn info_type(&mut self) -> u32 {
        let source_type = self.source_type;
        self.outside(Type);
        source_type
    }
    fn transition_free(&mut self) {
        self.outside(TransitionFree);
    }
    fn free_audio_actions(&mut self) {
        self.outside(FreeAudioActions);
    }
    fn free_audio_cb_list(&mut self) {
        self.outside(FreeAudioCbList);
    }
    fn free_caption_cb_list(&mut self) {
        self.outside(FreeCaptionCbList);
    }
    fn free_async_cache(&mut self) {
        self.outside(FreeAsyncCache);
    }
    fn free_async_frames(&mut self) {
        self.outside(FreeAsyncFrames);
    }
    fn free_filters(&mut self) {
        self.outside(FreeFilters);
    }
    fn free_media_actions(&mut self) {
        self.outside(FreeMediaActions);
    }
    fn destroy_filter_mutex(&mut self) {
        self.outside(DestroyFilterMutex);
    }
    fn destroy_audio_actions_mutex(&mut self) {
        self.outside(DestroyAudioActionsMutex);
    }
    fn destroy_audio_buf_mutex(&mut self) {
        self.outside(DestroyAudioBufMutex);
    }
    fn destroy_audio_cb_mutex(&mut self) {
        self.outside(DestroyAudioCbMutex);
    }
    fn destroy_audio_mutex(&mut self) {
        self.outside(DestroyAudioMutex);
    }
    fn destroy_caption_cb_mutex(&mut self) {
        self.outside(DestroyCaptionCbMutex);
    }
    fn destroy_async_mutex(&mut self) {
        self.outside(DestroyAsyncMutex);
    }
    fn destroy_media_actions_mutex(&mut self) {
        self.outside(DestroyMediaActionsMutex);
    }
    fn destroy_settings_mutex(&mut self) {
        self.outside(DestroySettingsMutex);
    }
    fn release_private_settings(&mut self) {
        self.outside(ReleasePrivateSettings);
    }
    fn context_data_free(&mut self) {
        self.outside(ContextDataFree);
    }
    fn owns_info_id(&mut self) -> bool {
        let owns = self.owns_info_id;
        self.outside(OwnsInfoId);
        owns
    }
    fn free_info_id(&mut self) {
        assert!(self.owns_info_id, "a borrowed id freed");
        self.outside(FreeInfoId);
    }
    fn free_unversioned_id(&mut self) {
        assert!(self.owns_info_id, "a borrowed unversioned id freed");
        self.outside(FreeUnversionedId);
    }
    fn free_source(&mut self) {
        self.outside(FreeSource);
        self.freed = true;
    }
}

fn run(mut model: Model) -> Model {
    destroy_defer(&mut model);
    assert!(model.freed, "the source is freed: {:?}", model.events);
    assert!(!model.in_graphics, "the graphics context is left");
    model
}

/// The C's events from the cache loop on, for `cache` frames, `texrenders`
/// set, `source_type` and `owns`.
fn expected(
    data: bool,
    cache: usize,
    texrenders: [bool; 4],
    source_type: u32,
    owns: bool,
) -> Vec<Event> {
    let mut events = vec![ContextWait, SignalDestroy, HasData];
    if data {
        events.extend([TypeDestroy, ClearData]);
    }
    events.extend([
        LogDestroyed,
        MonitorDestroy,
        UnregisterPushToTalk,
        UnregisterPushToMute,
        UnregisterMutePair,
        UnregisterMonitorPair,
    ]);
    for index in 0..cache {
        events.extend([CacheNum, DecrefFrame(index)]);
    }
    events.extend([CacheNum, EnterGraphics, HasAsyncTexrender]);
    if texrenders[0] {
        events.push(DestroyAsyncTexrender);
    }
    events.push(HasAsyncPrevTexrender);
    if texrenders[1] {
        events.push(DestroyAsyncPrevTexrender);
    }
    for plane in 0..MAX_AV_PLANES {
        events.extend([DestroyAsyncTexture(plane), DestroyAsyncPrevTexture(plane)]);
    }
    events.push(HasFilterTexrender);
    if texrenders[2] {
        events.push(DestroyFilterTexrender);
    }
    events.push(HasColorSpaceTexrender);
    if texrenders[3] {
        events.push(DestroyColorSpaceTexrender);
    }
    events.push(LeaveGraphics);
    events.extend((0..MAX_AV_PLANES).map(FreeAudioData));
    events.extend((0..MAX_AUDIO_CHANNELS).map(FreeAudioInput));
    events.extend([
        DestroyResampler,
        FreeAudioOutput,
        FreeAudioMix,
        DestroyPreloadFrame,
        Type,
    ]);
    if source_type == OBS_SOURCE_TYPE_TRANSITION {
        events.push(TransitionFree);
    }
    events.extend([
        FreeAudioActions,
        FreeAudioCbList,
        FreeCaptionCbList,
        FreeAsyncCache,
        FreeAsyncFrames,
        FreeFilters,
        FreeMediaActions,
        DestroyFilterMutex,
        DestroyAudioActionsMutex,
        DestroyAudioBufMutex,
        DestroyAudioCbMutex,
        DestroyAudioMutex,
        DestroyCaptionCbMutex,
        DestroyAsyncMutex,
        DestroyMediaActionsMutex,
        DestroySettingsMutex,
        ReleasePrivateSettings,
        ContextDataFree,
        OwnsInfoId,
    ]);
    if owns {
        events.extend([FreeInfoId, FreeUnversionedId]);
    }
    events.push(FreeSource);
    events
}

#[test]
fn the_full_c_order_for_an_input() {
    let model = run(Model::new());
    assert_eq!(
        model.events,
        expected(true, 0, [false; 4], 0, false),
        "{:?}",
        model.events
    );
    // The wait comes before anything else; the source goes last.
    assert_eq!(model.events.first(), Some(&ContextWait));
    assert_eq!(model.events.last(), Some(&FreeSource));
}

#[test]
fn the_type_destroy_runs_only_with_data_and_clears_it() {
    let model = run(Model::new());
    assert_eq!(model.count(TypeDestroy), 1);
    assert_eq!(model.count(ClearData), 1);
    assert!(!model.data);
    assert!(model.position(SignalDestroy) < model.position(TypeDestroy));
    assert!(model.position(TypeDestroy) < model.position(LogDestroyed));

    let mut without = Model::new();
    without.data = false;
    let model = run(without);
    assert_eq!(model.count(TypeDestroy), 0);
    assert_eq!(model.count(ClearData), 0);
    assert_eq!(model.events, expected(false, 0, [false; 4], 0, false));
}

#[test]
fn the_data_is_read_after_the_signal() {
    // The signal's handlers can change it: the check reads it after.
    let mut model = Model::new();
    model.changes.push(Change {
        at: 2,
        data: Some(false),
        ..Change::default()
    });
    assert_eq!(run(model).count(TypeDestroy), 0);
    let mut model = Model::new();
    model.data = false;
    model.changes.push(Change {
        at: 2,
        data: Some(true),
        ..Change::default()
    });
    assert_eq!(run(model).count(TypeDestroy), 1);
}

#[test]
fn every_cached_frame_is_decrefd_in_order() {
    for cache in 0..=5 {
        let mut model = Model::new();
        model.cache = cache;
        let model = run(model);
        let decrefs: Vec<Event> = model
            .events
            .iter()
            .copied()
            .filter(|event| matches!(event, DecrefFrame(_)))
            .collect();
        assert_eq!(decrefs, (0..cache).map(DecrefFrame).collect::<Vec<_>>());
        // The count is read before each frame and once more at the end.
        assert_eq!(model.count(CacheNum), cache + 1);
        assert_eq!(model.events, expected(true, cache, [false; 4], 0, false));
    }
}

#[test]
fn the_cache_count_is_read_before_each_frame() {
    // A decref that grows the cache: the loop goes on to the new count.
    let mut model = Model::new();
    model.cache = 1;
    let at = expected(true, 1, [false; 4], 0, false)
        .iter()
        .position(|event| *event == DecrefFrame(0))
        .unwrap()
        + 1;
    model.changes.push(Change {
        at,
        cache: Some(3),
        ..Change::default()
    });
    let model = run(model);
    assert_eq!(model.count(DecrefFrame(2)), 1);
    assert_eq!(model.count(CacheNum), 4);
    // One that shrinks it: the loop stops.
    let mut model = Model::new();
    model.cache = 4;
    model.changes.push(Change {
        at,
        cache: Some(1),
        ..Change::default()
    });
    let model = run(model);
    assert_eq!(model.count(DecrefFrame(1)), 0);
    assert_eq!(model.count(CacheNum), 2);
}

#[test]
fn set_texrenders_are_destroyed_in_the_graphics_context() {
    for bits in 0..16u8 {
        let texrenders = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0];
        let mut model = Model::new();
        model.texrenders = texrenders;
        let model = run(model);
        assert_eq!(
            model.events,
            expected(true, 0, texrenders, 0, false),
            "{texrenders:?}"
        );
        for (set, event) in texrenders.iter().zip([
            DestroyAsyncTexrender,
            DestroyAsyncPrevTexrender,
            DestroyFilterTexrender,
            DestroyColorSpaceTexrender,
        ]) {
            assert_eq!(model.count(event), usize::from(*set), "{event:?}");
        }
        assert_eq!(model.count(EnterGraphics), 1);
        assert_eq!(model.count(LeaveGraphics), 1);
    }
}

#[test]
fn each_texrender_is_read_when_it_is_checked() {
    // The async texrender's destroy sets the others: each check sees it.
    let mut model = Model::new();
    model.texrenders = [true, false, false, false];
    let at = expected(true, 0, [true, false, false, false], 0, false)
        .iter()
        .position(|event| *event == DestroyAsyncTexrender)
        .unwrap()
        + 1;
    model.changes.push(Change {
        at,
        texrenders: Some([true; 4]),
        ..Change::default()
    });
    let model = run(model);
    assert_eq!(model.count(DestroyAsyncPrevTexrender), 1);
    assert_eq!(model.count(DestroyFilterTexrender), 1);
    assert_eq!(model.count(DestroyColorSpaceTexrender), 1);
}

#[test]
fn every_plane_texture_is_destroyed_plane_by_plane() {
    let model = run(Model::new());
    let textures: Vec<Event> = model
        .events
        .iter()
        .copied()
        .filter(|event| matches!(event, DestroyAsyncTexture(_) | DestroyAsyncPrevTexture(_)))
        .collect();
    let mut want = Vec::new();
    for plane in 0..MAX_AV_PLANES {
        want.extend([DestroyAsyncTexture(plane), DestroyAsyncPrevTexture(plane)]);
    }
    assert_eq!(textures, want);
    // Between the two texrender pairs.
    assert!(model.position(HasAsyncPrevTexrender) < model.position(DestroyAsyncTexture(0)));
    assert!(model.position(DestroyAsyncPrevTexture(7)) < model.position(HasFilterTexrender));
}

#[test]
fn every_audio_buffer_is_freed_after_the_graphics() {
    let model = run(Model::new());
    for plane in 0..MAX_AV_PLANES {
        assert_eq!(model.count(FreeAudioData(plane)), 1);
        assert!(model.position(LeaveGraphics) < model.position(FreeAudioData(plane)));
    }
    for channel in 0..MAX_AUDIO_CHANNELS {
        assert_eq!(model.count(FreeAudioInput(channel)), 1);
        assert!(model.position(FreeAudioData(7)) < model.position(FreeAudioInput(channel)));
    }
    assert!(model.position(FreeAudioInput(7)) < model.position(DestroyResampler));
    assert!(model.position(FreeAudioMix) < model.position(DestroyPreloadFrame));
}

#[test]
fn a_transition_is_freed_and_no_other_type() {
    for source_type in 0..5 {
        let mut model = Model::new();
        model.source_type = source_type;
        let model = run(model);
        assert_eq!(
            model.count(TransitionFree),
            usize::from(source_type == OBS_SOURCE_TYPE_TRANSITION),
            "{source_type}"
        );
        assert_eq!(
            model.events,
            expected(true, 0, [false; 4], source_type, false)
        );
    }
    // The type is read after the preload frame, not before.
    let mut model = Model::new();
    let at = expected(true, 0, [false; 4], 0, false)
        .iter()
        .position(|event| *event == DestroyPreloadFrame)
        .unwrap()
        + 1;
    model.changes.push(Change {
        at,
        source_type: Some(OBS_SOURCE_TYPE_TRANSITION),
        ..Change::default()
    });
    assert_eq!(run(model).count(TransitionFree), 1);
}

#[test]
fn owned_ids_are_freed_after_the_context() {
    let mut model = Model::new();
    model.owns_info_id = true;
    let model = run(model);
    assert_eq!(model.events, expected(true, 0, [false; 4], 0, true));
    assert!(model.position(ContextDataFree) < model.position(OwnsInfoId));
    assert!(model.position(FreeInfoId) < model.position(FreeUnversionedId));
    assert!(model.position(FreeUnversionedId) < model.position(FreeSource));
    // Borrowed ids are not freed.
    let model = run(Model::new());
    assert_eq!(model.count(FreeInfoId), 0);
    assert_eq!(model.count(FreeUnversionedId), 0);
    // The flag is read after the context is freed.
    let mut model = Model::new();
    let at = expected(true, 0, [false; 4], 0, false)
        .iter()
        .position(|event| *event == ContextDataFree)
        .unwrap()
        + 1;
    model.changes.push(Change {
        at,
        owns_info_id: Some(true),
        ..Change::default()
    });
    assert_eq!(run(model).count(FreeInfoId), 1);
}

#[test]
fn lists_and_mutexes_go_in_the_c_order_then_the_settings() {
    let model = run(Model::new());
    let tail = [
        FreeAudioActions,
        FreeAudioCbList,
        FreeCaptionCbList,
        FreeAsyncCache,
        FreeAsyncFrames,
        FreeFilters,
        FreeMediaActions,
        DestroyFilterMutex,
        DestroyAudioActionsMutex,
        DestroyAudioBufMutex,
        DestroyAudioCbMutex,
        DestroyAudioMutex,
        DestroyCaptionCbMutex,
        DestroyAsyncMutex,
        DestroyMediaActionsMutex,
        DestroySettingsMutex,
        ReleasePrivateSettings,
        ContextDataFree,
    ];
    let start = model.position(FreeAudioActions);
    assert_eq!(model.events.get(start..start + tail.len()), Some(&tail[..]));
    for event in tail {
        assert_eq!(model.count(event), 1, "{event:?}");
    }
}

#[test]
fn every_combination_matches_the_c_order() {
    let mut cases = 0;
    for data in [false, true] {
        for cache in [0, 1, 3] {
            for bits in 0..16u8 {
                let texrenders = [bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0];
                for source_type in [0, 1, OBS_SOURCE_TYPE_TRANSITION, 3] {
                    for owns in [false, true] {
                        let model = run(Model {
                            data,
                            cache,
                            texrenders,
                            source_type,
                            owns_info_id: owns,
                            ..Model::new()
                        });
                        assert_eq!(
                            model.events,
                            expected(data, cache, texrenders, source_type, owns)
                        );
                        cases += 1;
                    }
                }
            }
        }
    }
    assert_eq!(cases, 2 * 3 * 16 * 4 * 2);
}
