//! Tier 1 tests for `obs_audio_monitoring::coreaudio_output`: the HAL and
//! AudioQueue halves of the CoreAudio monitor.
//!
//! Each test drives the fake host (`coreaudio_fake.rs`) and asserts the C's
//! branch order, its log lines and the state it leaves in `struct
//! audio_monitor`. The Tier 3 parity test compares the same scenarios
//! against the unchanged C.

use obs_audio_monitoring::coreaudio_output::{
    Log, OutputInfo, ResampleFormat, buffer_audio, create, destroy, fill_buffer, free,
    hal_speaker_layout, init, init_final, init_hal, on_audio_pause, on_audio_playback, reset,
};
use obs_audio_monitoring::pulse_monitor::DO_NOT_SELF_MONITOR;

use super::coreaudio_fake::{Fake, Source};

fn plain(fake: &mut Fake) -> usize {
    fake.add_source(Source::default())
}

#[test]
fn create_without_a_device_id_is_refused() {
    let mut fake = Fake::new();
    fake.device_id = None;
    let s = plain(&mut fake);
    assert!(create(&mut fake, s).is_none());
    // The shell was allocated and released with nothing built.
    assert_eq!(fake.releases.len(), 1);
    assert!(!fake.trace.contains(&"queue_new"));
    assert!(!fake.trace.contains(&"ring_create"));
}

#[test]
fn create_hal_registers_and_logs() {
    let mut fake = Fake::new();
    let s = plain(&mut fake);
    let m = create(&mut fake, s).expect("monitor");
    assert!(fake.monitor(m).use_hal);
    assert!(fake.monitor(m).active);
    assert_eq!(fake.monitor(m).hal_device_id, 1);
    assert_eq!(fake.monitor(m).hal_device_channels, 2);
    assert_eq!(fake.monitor(m).hal_rings.iter().filter(|&&r| r).count(), 2);
    assert_eq!(fake.monitor(m).buffer_size, 11520);
    assert_eq!(fake.monitor(m).wait_size, 34560);
    // The HAL path never initialises the queue's mutex.
    assert!(!fake.monitor(m).mutex_init);
    assert_eq!(fake.registered, vec![m]);
    assert_eq!(fake.sources[s].callbacks, 1);
    assert_eq!(fake.sources[s].pause_callbacks, 1);
    assert!(fake.trace.contains(&"io_proc_create"));
    assert!(fake.trace.contains(&"device_start"));
    assert_eq!(
        fake.logs,
        vec![Log::HalInitialized {
            channels: 2,
            sample_rate: 48000.0
        }]
    );
}

#[test]
fn create_queue_path_when_hal_device_unknown() {
    let mut fake = Fake::new();
    fake.default_output_device_ok = false;
    fake.translate_ok = false;
    fake.device_id = Some(b"dev-1");
    let s = plain(&mut fake);
    let m = create(&mut fake, s).expect("monitor");
    assert!(!fake.monitor(m).use_hal);
    assert!(fake.monitor(m).queue);
    assert!(fake.monitor(m).active);
    assert!(fake.monitor(m).mutex_init);
    assert_eq!(fake.monitor(m).buffers, [true, true, true]);
    assert_eq!(fake.monitor(m).empty_buffers, vec![1, 2, 3]);
    assert_eq!(fake.monitor(m).buffer_size, 11520);
    assert_eq!(fake.monitor(m).wait_size, 34560);
    // One CFString for the HAL UID translation, one for the queue's device.
    assert_eq!(fake.cfstrings.len(), 2);
    assert!(fake.trace.contains(&"queue_new"));
    assert!(fake.trace.contains(&"queue_set_device"));
    assert!(fake.trace.contains(&"queue_start"));
    assert_eq!(fake.logs, Vec::new());
}

#[test]
fn self_monitor_is_ignored() {
    let mut fake = Fake::new();
    let src = Source {
        output_flags: DO_NOT_SELF_MONITOR,
        settings_device_id: Some(b"default"),
        ..Source::default()
    };
    let s = fake.add_source(src);
    let m = create(&mut fake, s).expect("monitor");
    assert!(fake.monitor(m).ignore);
    assert!(!fake.monitor(m).use_hal);
    assert!(!fake.monitor(m).queue);
    assert!(!fake.monitor(m).active);
    assert_eq!(fake.sources[s].callbacks, 0);
    assert_eq!(fake.sources[s].pause_callbacks, 0);
    assert!(!fake.trace.contains(&"add_callback"));
    assert!(!fake.trace.contains(&"ring_create"));
}

#[test]
fn queue_create_failure_logs_and_refuses() {
    let mut fake = Fake::new();
    fake.default_output_device_ok = false;
    fake.translate_ok = false;
    fake.device_id = Some(b"dev-1");
    fake.queue_new_status = -1;
    let s = plain(&mut fake);
    assert!(create(&mut fake, s).is_none());
    assert!(fake.logs.contains(&Log::QueueCreateFailed { status: -1 }));
    // The failed create removed the callbacks init_final never added.
    assert_eq!(fake.sources[s].callbacks, -1);
    assert_eq!(fake.releases.len(), 1);
}

#[test]
fn init_hal_ring_failure_cleans_up() {
    let mut fake = Fake::new();
    fake.ring_create_fails = Some(1);
    let m = fake.add_monitor();
    fake.monitor_mut(m).channels = 2;
    let info = fake.output_info;
    assert!(!init_hal(&mut fake, m, info));
    assert!(!fake.monitor(m).active);
    assert!(!fake.monitor(m).io_proc);
    assert_eq!(fake.monitor(m).hal_rings.iter().filter(|&&r| r).count(), 0);
    // Every ring slot is destroyed, the first one included.
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "ring_destroy").count(),
        8
    );
    assert_eq!(fake.monitor(m).hal_device_id, 0);
    assert!(!fake.monitor(m).resampler);
}

#[test]
fn init_hal_bad_stream_format_refuses_before_rings() {
    let mut fake = Fake::new();
    fake.stream_format.bits_per_channel = 16;
    let m = fake.add_monitor();
    fake.monitor_mut(m).channels = 2;
    let info = fake.output_info;
    assert!(!init_hal(&mut fake, m, info));
    assert!(!fake.trace.contains(&"ring_create"));
    assert!(!fake.trace.contains(&"resampler_create"));
}

#[test]
fn init_hal_io_proc_failure_destroys_resampler_and_rings() {
    let mut fake = Fake::new();
    fake.io_proc_create_status = -1;
    let m = fake.add_monitor();
    fake.monitor_mut(m).channels = 2;
    let info = fake.output_info;
    assert!(!init_hal(&mut fake, m, info));
    assert!(!fake.monitor(m).active);
    assert!(!fake.monitor(m).use_hal);
    assert!(!fake.monitor(m).resampler);
    assert!(fake.trace.contains(&"resampler_destroy"));
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "ring_destroy").count(),
        8
    );
    assert!(!fake.trace.contains(&"device_start"));
}

#[test]
fn fill_buffer_needs_a_whole_buffer() {
    let mut fake = Fake::new();
    let m = fake.add_monitor();
    fake.monitor_mut(m).buffer_size = 100;
    fake.monitor_mut(m).new_data = vec![0; 50];
    assert!(!fill_buffer(&mut fake, m));
    assert_eq!(fake.monitor(m).new_data.len(), 50);
}

#[test]
fn fill_buffer_enqueue_failure_recovers() {
    let mut fake = Fake::new();
    fake.enqueue_status = -9;
    let m = fake.add_monitor();
    fake.monitor_mut(m).buffer_size = 100;
    fake.monitor_mut(m).wait_size = 300;
    fake.monitor_mut(m).new_data = vec![0; 200];
    fake.monitor_mut(m).empty_buffers = vec![1];
    // The pacing's recovery answers true, so the fill loop is told to stop
    // (the C's answers false and keeps filling the other buffers).
    assert!(!fill_buffer(&mut fake, m));
    assert!(fake.monitor(m).paused);
    assert_eq!(fake.monitor(m).wait_size, 300);
    assert_eq!(fake.monitor(m).empty_buffers, vec![1]);
    // The buffer was filled from the queued audio before the enqueue failed,
    // so one buffer's worth is gone even though the buffer went back on the
    // list, and the fill loop stopped with the rest still queued.
    assert_eq!(fake.monitor(m).new_data.len(), 100);
    assert_eq!(fake.logs[0], Log::EnqueueBufferFailed { status: -9 });
    assert_eq!(fake.logs[1], Log::FailedToEnqueueBuffer);
    let stopped = fake.trace.iter().position(|&t| t == "queue_stop");
    let enqueued = fake.trace.iter().position(|&t| t == "buffer_enqueue");
    assert!(stopped > enqueued);
}

#[test]
fn pause_hal_clears_rings_queue_path_frees_data() {
    let mut fake = Fake::new();
    let m = fake.add_monitor();
    fake.monitor_mut(m).use_hal = true;
    fake.monitor_mut(m).channels = 2;
    on_audio_pause(&mut fake, m);
    assert_eq!(fake.trace.iter().filter(|&&t| t == "ring_clear").count(), 2);

    let mut fake = Fake::new();
    let m = fake.add_monitor();
    fake.monitor_mut(m).new_data = vec![1, 2, 3];
    on_audio_pause(&mut fake, m);
    assert!(fake.monitor(m).new_data.is_empty());
    assert!(fake.trace.is_empty());
}

#[test]
fn playback_inactive_and_zero_refs_return_early() {
    let mut fake = Fake::new();
    let s = plain(&mut fake);
    let m = fake.add_monitor();
    on_audio_playback(&mut fake, m, s, ());
    assert!(!fake.trace.contains(&"resample"));

    let mut fake = Fake::new();
    let src = Source {
        activate_refs: 0,
        ..Source::default()
    };
    let s = fake.add_source(src);
    let m = fake.add_monitor();
    fake.monitor_mut(m).active = true;
    on_audio_playback(&mut fake, m, s, ());
    assert!(!fake.trace.contains(&"resample"));
}

#[test]
fn playback_resample_failure_writes_nothing() {
    let mut fake = Fake::new();
    fake.resample_ok = false;
    let s = plain(&mut fake);
    let m = fake.add_monitor();
    fake.monitor_mut(m).active = true;
    fake.monitor_mut(m).use_hal = true;
    fake.monitor_mut(m).channels = 2;
    on_audio_playback(&mut fake, m, s, ());
    assert!(fake.trace.contains(&"resample"));
    assert!(!fake.trace.contains(&"ring_write"));
    assert!(fake.monitor(m).new_data.is_empty());
}

#[test]
fn playback_hal_writes_rings_with_volume() {
    let mut fake = Fake::new();
    fake.resample_frames = 480;
    let src = Source {
        user_volume: 0.5,
        ..Source::default()
    };
    let s = fake.add_source(src);
    let m = fake.add_monitor();
    fake.monitor_mut(m).active = true;
    fake.monitor_mut(m).use_hal = true;
    fake.monitor_mut(m).channels = 2;
    on_audio_playback(&mut fake, m, s, ());
    assert_eq!(fake.trace.iter().filter(|&&t| t == "ring_write").count(), 2);
    // The HAL path writes straight to the rings: nothing is queued.
    assert!(fake.monitor(m).new_data.is_empty());
    assert_eq!(fake.calls.len(), 1);
    assert_eq!(fake.call(0).monitor, m);
}

#[test]
fn playback_queue_pushes_and_starts_when_wait_over() {
    let mut fake = Fake::new();
    fake.resample_frames = 5000;
    let s = plain(&mut fake);
    let m = fake.add_monitor();
    fake.monitor_mut(m).active = true;
    fake.monitor_mut(m).channels = 2;
    fake.monitor_mut(m).buffer_size = 11520;
    fake.monitor_mut(m).wait_size = 34560;
    fake.monitor_mut(m).paused = true;
    fake.monitor_mut(m).empty_buffers = vec![1, 2, 3];
    on_audio_playback(&mut fake, m, s, ());
    // 2 ch * 4 bytes * 5000 frames = 40000 bytes, over the 34560-byte wait:
    // the wait size is cleared, three buffers are filled and the paused queue
    // is started again.
    assert!(!fake.monitor(m).paused);
    assert_eq!(fake.monitor(m).wait_size, 0);
    assert!(fake.monitor(m).empty_buffers.is_empty());
    assert_eq!(fake.monitor(m).new_data.len(), 40000 - 3 * 11520);
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&t| t == "buffer_enqueue")
            .count(),
        3
    );
    assert!(fake.trace.contains(&"queue_start"));
}

#[test]
fn buffer_audio_pauses_when_all_buffers_back() {
    let mut fake = Fake::new();
    let m = fake.add_monitor();
    fake.monitor_mut(m).buffer_size = 11520;
    fake.monitor_mut(m).wait_size = 0;
    buffer_audio(&mut fake, m, 1);
    // only one buffer back, not all three: no pause
    assert!(!fake.monitor(m).paused);
    buffer_audio(&mut fake, m, 2);
    buffer_audio(&mut fake, m, 3);
    assert!(fake.monitor(m).paused);
    assert_eq!(fake.monitor(m).wait_size, 34560);
    assert!(fake.trace.contains(&"queue_pause"));
}

#[test]
fn buffer_audio_refills_then_pauses_when_all_buffers_back() {
    let mut fake = Fake::new();
    let m = fake.add_monitor();
    fake.monitor_mut(m).buffer_size = 11520;
    fake.monitor_mut(m).new_data = vec![0; 11520 + 10];
    fake.monitor_mut(m).empty_buffers = vec![1];
    // The returned buffer joins the deque and the front buffer is refilled
    // from the queued audio.
    buffer_audio(&mut fake, m, 2);
    assert_eq!(fake.monitor(m).empty_buffers, vec![2]);
    assert_eq!(fake.monitor(m).new_data.len(), 10);
    assert!(!fake.monitor(m).paused);
    buffer_audio(&mut fake, m, 1);
    assert!(!fake.monitor(m).paused);
    buffer_audio(&mut fake, m, 3);
    // Three buffers back and nothing left to fill: pause and wait again.
    assert!(fake.monitor(m).paused);
    assert_eq!(fake.monitor(m).wait_size, 34560);
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "queue_pause").count(),
        1
    );
}

#[test]
fn free_hal_stops_device_and_destroys_rings() {
    let mut fake = Fake::new();
    let s = plain(&mut fake);
    let m = fake.add_monitor();
    fake.monitor_mut(m).source = Some(s);
    fake.monitor_mut(m).use_hal = true;
    fake.monitor_mut(m).io_proc = true;
    fake.monitor_mut(m).resampler = true;
    free(&mut fake, m);
    assert!(fake.trace.contains(&"device_stop"));
    assert!(fake.trace.contains(&"io_proc_destroy"));
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "ring_destroy").count(),
        8
    );
    assert!(!fake.monitor(m).use_hal);
    assert!(!fake.monitor(m).active);
    // The HAL teardown returns before the queue half's resampler and deques.
    assert!(!fake.trace.contains(&"queue_dispose"));
    assert_eq!(fake.sources[s].callbacks, -1);
}

#[test]
fn free_queue_stops_disposes_and_frees() {
    let mut fake = Fake::new();
    let s = plain(&mut fake);
    let m = fake.add_monitor();
    fake.monitor_mut(m).source = Some(s);
    fake.monitor_mut(m).active = true;
    fake.monitor_mut(m).queue = true;
    fake.monitor_mut(m).buffers = [true, true, false];
    fake.monitor_mut(m).resampler = true;
    fake.monitor_mut(m).new_data = vec![1, 2, 3];
    free(&mut fake, m);
    assert!(fake.trace.contains(&"queue_stop"));
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "buffer_free").count(),
        2
    );
    assert!(fake.trace.contains(&"queue_dispose"));
    assert!(fake.trace.contains(&"resampler_destroy"));
    assert!(fake.monitor(m).new_data.is_empty());
    let stop = fake.trace.iter().position(|&t| t == "queue_stop");
    let dispose = fake.trace.iter().position(|&t| t == "queue_dispose");
    assert!(stop < dispose);
}

#[test]
fn init_final_skips_ignored() {
    let mut fake = Fake::new();
    let s = plain(&mut fake);
    let m = fake.add_monitor();
    fake.monitor_mut(m).source = Some(s);
    fake.monitor_mut(m).ignore = true;
    init_final(&mut fake, m);
    assert_eq!(fake.sources[s].callbacks, 0);
    assert_eq!(fake.sources[s].pause_callbacks, 0);
    assert!(!fake.trace.contains(&"add_callback"));
}

#[test]
fn reset_reinits_in_place_and_destroy_unregisters() {
    let mut fake = Fake::new();
    let s = plain(&mut fake);
    let m = create(&mut fake, s).expect("monitor");
    reset(&mut fake, m);
    assert!(fake.monitor(m).use_hal);
    assert_eq!(fake.registered, vec![m]);
    assert_eq!(fake.releases.len(), 0);
    assert_eq!(fake.sources[s].callbacks, 1);
    destroy(&mut fake, Some(m));
    assert!(fake.registered.is_empty());
    assert_eq!(fake.releases, vec![m]);
    assert_eq!(fake.sources[s].callbacks, 0);
    destroy(&mut fake, None);
    // A fresh monitor re-inits from the world left behind.
    let m2 = fake.add_monitor();
    assert!(init(&mut fake, m2, s));
    assert!(fake.monitor(m2).use_hal);
}

#[test]
fn init_hal_stereo_mix_to_mono_device_downmixes_and_sizes_single_ring() {
    let mut fake = Fake::new();
    fake.output_info = OutputInfo {
        sample_rate: 48000,
        speakers: 2, // SPEAKERS_STEREO
    };
    fake.stream_format.channels = 1; // Mono HAL output (e.g. Bluetooth HFP headset)
    let s = plain(&mut fake);

    let m = create(&mut fake, s).expect("monitor");
    assert!(fake.monitor(m).use_hal);
    assert_eq!(fake.monitor(m).channels, 1);
    assert_eq!(fake.monitor(m).hal_device_channels, 1);
    assert_eq!(fake.monitor(m).hal_rings.iter().filter(|&&r| r).count(), 1);
    assert_eq!(
        fake.monitor(m).resampler_from,
        Some(ResampleFormat {
            sample_rate: 48000,
            speakers: 2,
            planar: true,
        })
    );
    assert_eq!(
        fake.monitor(m).resampler_to,
        Some(ResampleFormat {
            sample_rate: 48000,
            speakers: 1, // SPEAKERS_MONO
            planar: true,
        })
    );
    assert_eq!(
        fake.logs,
        vec![Log::HalInitialized {
            channels: 1,
            sample_rate: 48000.0,
        }]
    );

    // Playback writes only the single mono ring and pause clears only that ring.
    on_audio_playback(&mut fake, m, s, ());
    assert_eq!(fake.trace.iter().filter(|&&t| t == "ring_write").count(), 1);
    on_audio_pause(&mut fake, m);
    assert_eq!(fake.trace.iter().filter(|&&t| t == "ring_clear").count(), 1);
}

#[test]
fn init_hal_mono_mix_to_stereo_device_upmixes_and_sizes_two_rings() {
    let mut fake = Fake::new();
    fake.output_info = OutputInfo {
        sample_rate: 48000,
        speakers: 1, // SPEAKERS_MONO
    };
    fake.stream_format.channels = 2; // Stereo HAL output
    let s = plain(&mut fake);

    let m = create(&mut fake, s).expect("monitor");
    assert!(fake.monitor(m).use_hal);
    assert_eq!(fake.monitor(m).channels, 2);
    assert_eq!(fake.monitor(m).hal_device_channels, 2);
    assert_eq!(fake.monitor(m).hal_rings.iter().filter(|&&r| r).count(), 2);
    assert_eq!(
        fake.monitor(m).resampler_to,
        Some(ResampleFormat {
            sample_rate: 48000,
            speakers: 2, // SPEAKERS_STEREO
            planar: true,
        })
    );
}

#[test]
fn init_hal_unsupported_channel_counts_fall_back_to_audioqueue() {
    for unsupported in [0u32, 7, 9, 16] {
        let mut fake = Fake::new();
        fake.output_info = OutputInfo {
            sample_rate: 48000,
            speakers: 2, // SPEAKERS_STEREO
        };
        fake.stream_format.channels = unsupported;
        let s = plain(&mut fake);

        let m = create(&mut fake, s).expect("fallback to AudioQueue");
        assert!(
            !fake.monitor(m).use_hal,
            "HAL must fall back to AudioQueue for unsupported channel count {unsupported}"
        );
        assert!(fake.monitor(m).queue);
        assert_eq!(fake.monitor(m).channels, 2);
        assert!(!fake.trace.contains(&"ring_create"));
        assert_eq!(
            fake.monitor(m).resampler_to,
            Some(ResampleFormat {
                sample_rate: 48000,
                speakers: 2,
                planar: false,
            })
        );
    }
}

#[test]
fn init_hal_mono_failure_restores_obs_channels_for_audioqueue_fallback() {
    let mut fake = Fake::new();
    fake.output_info = OutputInfo {
        sample_rate: 48000,
        speakers: 2, // SPEAKERS_STEREO
    };
    fake.stream_format.channels = 1;
    fake.io_proc_create_status = -1;
    let s = plain(&mut fake);

    let m = create(&mut fake, s).expect("fallback to AudioQueue");
    assert!(!fake.monitor(m).use_hal);
    assert!(fake.monitor(m).queue);
    // AudioQueue fallback must keep the OBS stereo channel count (2), not the failed HAL's 1.
    assert_eq!(fake.monitor(m).channels, 2);
    assert_eq!(
        fake.monitor(m).resampler_to,
        Some(ResampleFormat {
            sample_rate: 48000,
            speakers: 2,
            planar: false,
        })
    );
}

#[test]
fn hal_speaker_layout_maps_supported_counts_and_rejects_others() {
    assert_eq!(hal_speaker_layout(0), None);
    assert_eq!(hal_speaker_layout(1), Some(1));
    assert_eq!(hal_speaker_layout(2), Some(2));
    assert_eq!(hal_speaker_layout(3), Some(3));
    assert_eq!(hal_speaker_layout(4), Some(4));
    assert_eq!(hal_speaker_layout(5), Some(5));
    assert_eq!(hal_speaker_layout(6), Some(6));
    assert_eq!(hal_speaker_layout(7), None);
    assert_eq!(hal_speaker_layout(8), Some(8));
    for channels in 9..=16 {
        assert_eq!(hal_speaker_layout(channels), None);
    }
}

#[test]
fn create_retries_when_selection_changes_during_open() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"dev-1");
    fake.change_device_on("cfstring_create", Some(b"dev-2"));
    let s = plain(&mut fake);

    let m = create(&mut fake, s).expect("monitor opened on new device");
    assert_eq!(
        fake.copied_device_ids,
        vec![Some(b"dev-1".to_vec()), Some(b"dev-2".to_vec())]
    );
    assert_eq!(
        fake.cf_uids,
        vec![Some(b"dev-1".to_vec()), Some(b"dev-2".to_vec())]
    );
    assert_eq!(fake.registered, vec![m]);
    assert_eq!(fake.releases, vec![0]);
    assert_eq!(fake.sources[s].callbacks, 1);
    assert!(fake.monitor(m).use_hal);
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "add_callback").count(),
        1
    );
    assert!(fake.locked_server_calls.is_empty());
}

#[test]
fn create_retries_when_selection_changes_during_audioqueue_start() {
    let mut fake = Fake::new();
    fake.default_output_device_ok = false;
    fake.change_device_on("queue_start", Some(b"dev-2"));
    let s = plain(&mut fake);

    let m = create(&mut fake, s).expect("monitor opened on new device");
    assert_eq!(
        fake.copied_device_ids,
        vec![Some(b"default".to_vec()), Some(b"dev-2".to_vec())]
    );
    assert_eq!(fake.registered, vec![m]);
    assert_eq!(fake.releases, vec![0]);
    assert_eq!(fake.sources[s].callbacks, 1);
    assert!(fake.monitor(m).use_hal);
    assert!(!fake.trace.contains(&"remove_callback"));
    assert_eq!(fake.trace.iter().filter(|&&t| t == "queue_stop").count(), 1);
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "queue_dispose").count(),
        1
    );
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "add_callback").count(),
        1
    );
    assert!(fake.locked_server_calls.is_empty());
}

#[test]
fn create_rejects_monitor_when_selection_changes_before_registration() {
    let mut fake = Fake::new();
    fake.change_device_on("register", Some(b"dev-2"));
    let s = plain(&mut fake);

    let m = create(&mut fake, s).expect("monitor opened on new device");
    assert_eq!(m, 1);
    assert_eq!(
        fake.copied_device_ids,
        vec![Some(b"default".to_vec()), Some(b"dev-2".to_vec())]
    );
    assert_eq!(fake.registered, vec![m]);
    assert_eq!(fake.releases, vec![0]);
    assert!(!fake.trace.contains(&"remove_callback"));
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "add_callback").count(),
        1
    );
    assert!(fake.monitor(m).use_hal);
    assert_eq!(fake.sources[s].callbacks, 1);
    assert!(fake.locked_server_calls.is_empty());
}

#[test]
fn create_retries_after_failed_open_when_selection_changed() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"dev-1");
    fake.translate_ok = false;
    fake.queue_new_status = -1;
    fake.change_device_on("cfstring_create", Some(b"dev-2"));
    let s = plain(&mut fake);

    assert!(create(&mut fake, s).is_none());
    assert_eq!(
        fake.copied_device_ids,
        vec![Some(b"dev-1".to_vec()), Some(b"dev-2".to_vec())]
    );
    assert_eq!(fake.releases, vec![0, 1]);
    assert!(fake.registered.is_empty());
    assert_eq!(
        fake.logs
            .iter()
            .filter(|log| matches!(log, Log::QueueCreateFailed { status: -1 }))
            .count(),
        2
    );
    assert!(fake.locked_server_calls.is_empty());
}

#[test]
fn create_gives_up_after_bounded_attempts_when_selection_keeps_changing() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"dev-0");
    for id in [
        b"dev-1".as_slice(),
        b"dev-2".as_slice(),
        b"dev-3".as_slice(),
        b"dev-4".as_slice(),
        b"dev-5".as_slice(),
        b"dev-6".as_slice(),
        b"dev-7".as_slice(),
        b"dev-8".as_slice(),
    ] {
        fake.change_device_on("cfstring_create", Some(id));
    }
    let s = plain(&mut fake);

    assert!(create(&mut fake, s).is_none());
    assert_eq!(fake.copied_device_ids.len(), 8);
    assert_eq!(fake.releases.len(), 8);
    assert!(fake.registered.is_empty());
    assert_eq!(fake.sources[s].callbacks, 0);
    assert!(!fake.trace.contains(&"add_callback"));
    assert!(!fake.trace.contains(&"remove_callback"));
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&t| t == "io_proc_destroy")
            .count(),
        8
    );
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "device_stop").count(),
        8
    );
    assert!(fake.locked_server_calls.is_empty());
}

#[test]
fn reset_retries_when_selection_changes_during_reopen() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"dev-1");
    let s = plain(&mut fake);
    let m = create(&mut fake, s).expect("monitor");
    assert_eq!(fake.copied_device_ids, vec![Some(b"dev-1".to_vec())]);

    fake.change_device_on("cfstring_create", Some(b"dev-2"));
    reset(&mut fake, m);

    assert_eq!(
        fake.copied_device_ids,
        vec![
            Some(b"dev-1".to_vec()),
            Some(b"dev-1".to_vec()),
            Some(b"dev-2".to_vec())
        ]
    );
    assert_eq!(
        fake.cf_uids,
        vec![
            Some(b"dev-1".to_vec()),
            Some(b"dev-1".to_vec()),
            Some(b"dev-2".to_vec())
        ]
    );
    assert!(fake.monitor(m).use_hal);
    assert!(fake.monitor(m).active);
    assert_eq!(fake.registered, vec![m]);
    assert_eq!(fake.releases.len(), 0);
    assert_eq!(fake.sources[s].callbacks, 1);
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&t| t == "remove_callback")
            .count(),
        1
    );
    assert_eq!(
        fake.trace.iter().filter(|&&t| t == "add_callback").count(),
        2
    );
    assert!(fake.locked_server_calls.is_empty());
}

#[test]
fn reset_exhaustion_leaves_a_zeroed_monitor_with_its_source() {
    let mut fake = Fake::new();
    fake.device_id = Some(b"dev-1");
    fake.translate_ok = false;
    fake.stream_format_status = -1;
    let s = plain(&mut fake);
    let m = create(&mut fake, s).expect("monitor");
    assert!(fake.monitor(m).queue);
    assert!(fake.monitor(m).active);
    assert_eq!(fake.sources[s].callbacks, 1);

    for id in [
        b"dev-2".as_slice(),
        b"dev-3".as_slice(),
        b"dev-4".as_slice(),
        b"dev-5".as_slice(),
        b"dev-6".as_slice(),
        b"dev-7".as_slice(),
        b"dev-8".as_slice(),
        b"dev-9".as_slice(),
        b"dev-10".as_slice(),
        b"dev-11".as_slice(),
        b"dev-12".as_slice(),
        b"dev-13".as_slice(),
        b"dev-14".as_slice(),
        b"dev-15".as_slice(),
        b"dev-16".as_slice(),
        b"dev-17".as_slice(),
    ] {
        fake.change_device_on("cfstring_create", Some(id));
    }

    reset(&mut fake, m);

    let mon = fake.monitor(m);
    assert_eq!(mon.source, Some(s));
    assert!(!mon.queue);
    assert_eq!(mon.buffers, [false; 3]);
    assert!(!mon.resampler);
    assert!(!mon.active);
    assert!(!mon.mutex_init);
    assert_eq!(mon.channels, 0);
    assert_eq!(mon.buffer_size, 0);
    assert_eq!(mon.wait_size, 0);
    assert!(mon.empty_buffers.is_empty());
    assert!(mon.new_data.is_empty());
    assert_eq!(fake.sources[s].callbacks, 0);
    assert_eq!(fake.registered, vec![m]);
    assert!(fake.releases.is_empty());
    assert_eq!(fake.copied_device_ids.len(), 1 + 8);
    assert_eq!(fake.copied_device_ids[8], Some(b"dev-15".to_vec()));
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&event| event == "buffer_free")
            .count(),
        27
    );
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&event| event == "queue_dispose")
            .count(),
        9
    );
    assert!(fake.locked_server_calls.is_empty());

    destroy(&mut fake, Some(m));
    assert!(fake.registered.is_empty());
    assert_eq!(fake.releases, vec![m]);
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&event| event == "buffer_free")
            .count(),
        27
    );
    assert_eq!(
        fake.trace
            .iter()
            .filter(|&&event| event == "queue_dispose")
            .count(),
        9
    );
}

#[test]
fn device_id_snapshot_preserves_null_and_empty_distinction() {
    for id in [None, Some(b"".as_slice())] {
        let mut fake = Fake::new();
        fake.device_id = id;
        let s = plain(&mut fake);
        assert!(create(&mut fake, s).is_none());
        assert_eq!(fake.copied_device_ids, vec![id.map(<[u8]>::to_vec)]);
        assert_eq!(fake.releases, vec![0]);
        assert!(fake.locked_server_calls.is_empty());
    }
}
