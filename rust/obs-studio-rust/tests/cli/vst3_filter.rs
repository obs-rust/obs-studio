mod audio {
    use obs_vst3::filter::audio::*;

    fn passthrough(_: &mut [Vec<f32>], _: Option<&[Vec<f32>]>) {}

    #[test]
    fn returns_oldest_packet_and_preserves_planar_stride() {
        let mut filter = FilterAudio::new(2, 4, 5);
        assert!(
            filter
                .filter(10, &[&[1., 2., 3.], &[11., 12., 13.]], false, passthrough)
                .is_none()
        );
        let packet = filter
            .filter(
                20,
                &[&[4., 5., 6., 7., 8.], &[14., 15., 16., 17., 18.]],
                false,
                passthrough,
            )
            .unwrap();
        assert_eq!((packet.frames, packet.timestamp, packet.stride), (3, 5, 8));
        assert_eq!(&packet.samples[..3], &[1., 2., 3.]);
        assert_eq!(&packet.samples[8..11], &[11., 12., 13.]);
        let packet = filter
            .filter(30, &[&[9.], &[19.]], false, passthrough)
            .unwrap();
        assert_eq!((packet.frames, packet.timestamp), (5, 15));
        assert_eq!(&packet.samples[..5], &[4., 5., 6., 7., 8.]);
    }

    #[test]
    fn timestamp_gap_resets_only_above_one_second() {
        for gap in [999_999_999, 1_000_000_000, 1_000_000_001] {
            let mut filter = FilterAudio::new(1, 4, 5);
            assert!(
                filter
                    .filter(100, &[&[1., 2.]], false, passthrough)
                    .is_none()
            );
            let result = filter.filter(100 + gap, &[&[3., 4.]], false, passthrough);
            if gap > 1_000_000_000 {
                assert!(result.is_none());
                let packet = filter
                    .filter(101 + gap, &[&[5., 6.]], false, passthrough)
                    .unwrap();
                assert_eq!(packet.timestamp, 95 + gap);
                assert_eq!(&packet.samples[..2], &[3., 4.]);
            } else {
                let packet = result.unwrap();
                assert_eq!(packet.timestamp, 95);
                assert_eq!(&packet.samples[..2], &[1., 2.]);
            }
        }
    }

    #[test]
    fn short_sidechain_appends_full_silent_block_and_disconnect_clears_it() {
        let mut filter = FilterAudio::new(1, 4, 0);
        filter.capture_aux(10, &[&[1., 2.]]);
        let aux_copy = |main: &mut [Vec<f32>], aux: Option<&[Vec<f32>]>| {
            if let Some(aux) = aux {
                main[0].copy_from_slice(&aux[0]);
            }
        };
        let packet = filter.filter(20, &[&[9.; 4]], true, aux_copy).unwrap();
        assert_eq!(&packet.samples[..4], &[1., 2., 0., 0.]);
        filter.capture_aux(21, &[&[3.; 4]]);
        let packet = filter.filter(22, &[&[9.; 4]], true, aux_copy).unwrap();
        assert_eq!(&packet.samples[..4], &[0., 0., 3., 3.]);
        filter.disconnect_aux();
        let packet = filter.filter(23, &[&[9.; 4]], true, aux_copy).unwrap();
        assert_eq!(&packet.samples[..4], &[0.; 4]);
    }

    #[test]
    fn direct_mode_processes_variable_frames_with_zero_reblocking_latency() {
        let mut filter = FilterAudio::new_direct(2, 1024);
        let mut seen_blocks = Vec::new();

        // 128-frame packet (< max_frames) must process immediately with 0 ms delay.
        let l128: Vec<f32> = (0..128).map(|i| i as f32).collect();
        let r128: Vec<f32> = (0..128).map(|i| 1000.0 + i as f32).collect();
        let packet = filter
            .filter(50_000, &[&l128, &r128], false, |main, aux| {
                assert!(aux.is_none());
                seen_blocks.push(main[0].len());
                for ch in main.iter_mut() {
                    for s in ch.iter_mut() {
                        *s *= 2.0;
                    }
                }
            })
            .expect("direct mode must emit 128-frame packet immediately without reblocking");
        assert_eq!(packet.frames, 128);
        assert_eq!(packet.timestamp, 50_000);
        assert_eq!(packet.samples.as_ptr().align_offset(32), 0);
        assert_eq!(packet.samples[packet.stride..].as_ptr().align_offset(32), 0);
        assert_eq!(packet.samples[0], 0.0);
        assert_eq!(packet.samples[127], 254.0);
        assert_eq!(packet.samples[packet.stride], 2000.0);
        assert_eq!(seen_blocks, vec![128]);

        // 2050-frame packet (> max_frames=1024) must chunk into 1024 + 1024 + 2 immediately.
        seen_blocks.clear();
        let l2050: Vec<f32> = (0..2050).map(|i| i as f32).collect();
        let r2050: Vec<f32> = (0..2050).map(|i| -(i as f32)).collect();
        filter.capture_aux(60_000, &[&vec![1.0; 2050], &vec![2.0; 2050]]);
        let packet = filter
            .filter(60_000, &[&l2050, &r2050], true, |main, aux| {
                let aux = aux.expect("aux enabled");
                seen_blocks.push(main[0].len());
                for (ch, (m, a)) in main.iter_mut().zip(aux.iter()).enumerate() {
                    assert_eq!(m.len(), a.len());
                    for (ms, &as_) in m.iter_mut().zip(a.iter()) {
                        *ms += as_ + ch as f32;
                    }
                }
            })
            .expect("direct mode must emit >max_frames packet immediately via chunking");
        assert_eq!(seen_blocks, vec![1024, 1024, 2]);
        assert_eq!(packet.frames, 2050);
        assert_eq!(packet.timestamp, 60_000);
        assert_eq!(packet.samples[2049], 2050.0);
        assert_eq!(packet.samples[packet.stride + 2049], -2049.0 + 3.0);
    }
}

mod audio_differential {
    use obs_vst3::filter::audio::*;

    #[test]
    fn output_storage_is_aligned_for_obs_meter() {
        let mut filters: Vec<_> = (1..32)
            .map(|frames| FilterAudio::new(2, frames, 0))
            .collect();
        for (frames, filter) in (1..32).zip(&mut filters) {
            let input = vec![0.0; frames];
            let packet = filter
                .filter(1, &[&input, &input], false, |_, _| {})
                .unwrap();
            assert_eq!(packet.samples.as_ptr().align_offset(32), 0);
            assert_eq!(packet.samples[packet.stride..].as_ptr().align_offset(32), 0);
        }
    }

    #[test]
    fn generated_packets_match_native_filter_transcript() {
        let mut filter = FilterAudio::new(2, 4, 5);
        let mut seed = 0x5537_u32;
        let mut timestamp = 2_000_000_000_u64;
        let mut digest = 0xcbf2_9ce4_8422_2325_u64;
        let mut record = |value: u64| digest = (digest ^ value).wrapping_mul(0x0100_0000_01b3);
        for index in 0..2048 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            timestamp += 1 + u64::from((seed >> 16) % 64);
            if index % 37 == 0 {
                timestamp += 1_000_000_000;
            }
            if index % 61 == 0 {
                timestamp -= 1_500_000_000;
            }
            let frames = 1 + (seed >> 3) % 17;
            let aux_frames = (seed >> 9) % 13;
            let enabled = seed & 3 != 0;
            if index % 23 == 0 {
                filter.disconnect_aux();
            }
            let main: [_; 2] = std::array::from_fn(|channel| {
                (0..frames)
                    .map(|i| ((timestamp + 17 * channel as u64 + u64::from(i)) % 256) as f32)
                    .collect::<Vec<_>>()
            });
            let aux: [_; 2] = std::array::from_fn(|channel| {
                (0..aux_frames)
                    .map(|i| ((7 * timestamp + 43 * channel as u64 + u64::from(i)) % 32) as f32)
                    .collect::<Vec<_>>()
            });
            if aux_frames != 0 && enabled {
                filter.capture_aux(timestamp, &[&aux[0], &aux[1]]);
            }
            let packet = filter.filter(timestamp, &[&main[0], &main[1]], enabled, |main, aux| {
                for (channel, plane) in main.iter_mut().enumerate() {
                    for (index, sample) in plane.iter_mut().enumerate() {
                        *sample += aux.map_or(0.0, |aux| aux[channel][index]);
                    }
                }
            });
            if let Some(packet) = packet {
                record(packet.frames as u64);
                record(packet.timestamp);
                for channel in 0..2 {
                    let start = channel * packet.stride;
                    for sample in &packet.samples[start..start + packet.frames] {
                        record(u64::from(sample.to_bits()));
                    }
                }
            } else {
                record(0);
            }
        }
        // Measured against the C++ callback at 16bc737b4 with a deterministic
        // main-plus-aux processor and the same packet sequence.
        assert_eq!(digest, 0x9992_1b9e_fe30_9e4a);
    }
}

mod catalog {
    use obs_vst3::filter::catalog::*;
    use obs_vst3::filter::settings::Location;

    fn class(id: &str, path: &str, name: &str, plugin_name: &str, effect: bool) -> Class {
        Class {
            id: id.into(),
            path: path.into(),
            name: name.into(),
            plugin_name: plugin_name.into(),
            effect,
        }
    }

    #[test]
    fn unavailable_classes_are_removed_and_instruments_still_count_toward_module_size() {
        let catalog = Catalog::new(
            vec![
                class("z", "music", "Tone", "Music", false),
                class("a", "music", "Amp", "Music", true),
                class("b", "standalone", "Bass", "Bass", true),
                class("c", "removed", "Compressor", "Removed", true),
            ],
            |path| path != "removed",
        );
        assert_eq!(
            catalog.choices(),
            vec![("Amp (Music)".to_owned(), "a"), ("Bass".to_owned(), "b")]
        );
        assert_eq!(catalog.location("c"), None);
        assert_eq!(
            catalog.location("z"),
            Some(Location {
                path: "music",
                name: "Tone"
            })
        );
    }

    #[test]
    fn duplicate_id_resolution_uses_the_first_case_insensitively_sorted_class() {
        let catalog = Catalog::new(
            vec![
                class("same", "z", "AMP", "zebra", true),
                class("same", "a", "amp", "Alpine", true),
            ],
            |_| true,
        );
        assert_eq!(
            catalog.location("same"),
            Some(Location {
                path: "a",
                name: "amp"
            })
        );
    }
}

mod route {
    use obs_vst3::filter::route::*;

    #[test]
    fn failed_lookup_is_retried_after_three_seconds() {
        let mut route = Route::<u8>::default();
        assert_eq!(route.select("voice"), None);
        let lookup = route.lookup(10).unwrap();
        assert_eq!(lookup.name, "voice");
        assert_eq!(route.lookup(3_000_000_010), None);
        let next = route.lookup(3_000_000_011).unwrap();
        assert_eq!(route.attach(&next, 4), Ok(()));
        assert_eq!(route.lookup(7_000_000_000), None);
        assert_eq!(route.select("voice"), None);
        assert_eq!(route.select("none"), Some(4));
        assert_eq!(route.lookup(8_000_000_000), None);
    }

    #[test]
    fn delayed_result_cannot_attach_after_selection_leaves_and_returns() {
        let mut route = Route::<u8>::default();
        route.select("voice");
        let old = route.lookup(100).unwrap();
        route.select("effects");
        route.select("voice");
        let current = route.lookup(102).unwrap();
        assert_eq!(route.attach(&old, 1), Err(1));
        assert_eq!(route.attach(&current, 2), Ok(()));
        assert_eq!(route.select("effects"), Some(2));
    }
}

mod settings {
    use obs_vst3::filter::settings::*;
    use std::path::PathBuf;

    const SCANNED: Location<'_> = Location {
        path: "/new/Gain.vst3",
        name: "Gain",
    };

    /// An absolute VST3 folder on every host (`/old` is relative on Windows).
    fn root() -> PathBuf {
        std::env::temp_dir().join("obs-vst3-roots").join("VST3")
    }

    fn inside(rest: &str) -> String {
        root().join(rest).to_str().unwrap().to_owned()
    }

    #[test]
    fn initial_scene_load_prefers_scanner_and_falls_back_to_saved_metadata() {
        let roots = [root()];
        let path = inside("Gain.vst3");
        let saved = Location {
            path: &path,
            name: "Old name",
        };
        assert_eq!(
            change("", false, "gain", saved, &roots, || Some(SCANNED)),
            SelectionChange::Install {
                location: SCANNED,
                initial: true
            }
        );
        assert_eq!(
            change("", false, "gain", saved, &roots, || None),
            SelectionChange::Install {
                location: saved,
                initial: true
            }
        );
        assert_eq!(
            change("", false, "gain", saved, &roots, || Some(Location {
                path: "",
                name: "Invalid"
            })),
            SelectionChange::Install {
                location: saved,
                initial: true
            }
        );
    }

    #[test]
    fn clear_and_same_class_avoid_scanner_and_swap_does_not_restore_old_state() {
        let roots = [root()];
        let path = inside("Gain.vst3");
        let saved = Location {
            path: &path,
            name: "Old name",
        };
        assert_eq!(
            change("gain", true, "", saved, &roots, || panic!(
                "unexpected scan"
            )),
            SelectionChange::Clear
        );
        assert_eq!(
            change("gain", false, "gain", saved, &roots, || panic!(
                "unexpected scan"
            )),
            SelectionChange::Retain
        );
        assert_eq!(
            change("gain", false, "other", saved, &roots, || Some(SCANNED)),
            SelectionChange::Install {
                location: SCANNED,
                initial: false
            }
        );
    }

    /// #6488: a scene collection names a class the catalog does not have,
    /// with a module path of its own choosing. The filter must not load it.
    #[test]
    fn saved_module_outside_the_vst3_folders_is_not_loaded() {
        let roots = [root()];
        let elsewhere = std::env::temp_dir()
            .join("obs-vst3-roots")
            .join("Downloads")
            .join("Gain.vst3");
        let climbs = inside("../Downloads/Gain.vst3");
        for path in [elsewhere.to_str().unwrap(), climbs.as_str(), "Gain.vst3"] {
            let saved = Location {
                path,
                name: "Old name",
            };
            assert_eq!(
                change("", false, "gain", saved, &roots, || None),
                SelectionChange::Install {
                    location: Location {
                        path: "",
                        name: "Old name"
                    },
                    initial: true
                },
                "{path}"
            );
        }
        // The catalog's own path is the scanner's, so it stays trusted.
        let saved = Location {
            path: elsewhere.to_str().unwrap(),
            name: "Old name",
        };
        assert_eq!(
            change("", false, "gain", saved, &roots, || Some(SCANNED)),
            SelectionChange::Install {
                location: SCANNED,
                initial: true
            }
        );
    }

    #[test]
    fn module_paths_are_inside_a_root_only_component_by_component() {
        let roots = [root()];
        assert!(inside_roots(&inside("Gain.vst3"), &roots));
        assert!(inside_roots(&inside("Vendor/Gain.vst3"), &roots));
        let sibling = std::env::temp_dir()
            .join("obs-vst3-roots")
            .join("VST3-extra")
            .join("Gain.vst3");
        for path in [
            sibling.to_str().unwrap(),
            &inside("../Gain.vst3"),
            &inside("Vendor/../../Gain.vst3"),
            "Gain.vst3",
            "",
        ] {
            assert!(!inside_roots(path, &roots), "{path}");
        }
        assert!(!inside_roots(&inside("Gain.vst3"), &[]));
    }

    #[test]
    fn scene_state_hex_is_lowercase_on_save_and_strict_on_load() {
        assert_eq!(encode_state(&[0, 15, 16, 255]), "000f10ff");
        assert_eq!(decode_state("000F10ff"), Ok(vec![0, 15, 16, 255]));
        for invalid in ["", "0", "x1", "Å0", "12 3"] {
            assert_eq!(decode_state(invalid), Err(InvalidHex));
        }
    }
}

#[path = "../../../obs-vst3/src/ffi/access.rs"]
mod access;
#[path = "../../../obs-core/tests/obs_core/alloc_count.rs"]
mod alloc_count;

#[test]
fn vst3_gui_contention() {
    let host = access::Access::new((), ());
    let gui = host.gui().unwrap();
    let drops = std::thread::scope(|scope| {
        scope
            .spawn(|| (0..10000).filter(|_| host.audio().is_none()).count())
            .join()
            .unwrap()
    });
    drop(gui);
    let transition = host.lifecycle().unwrap();
    assert!(host.audio().is_none());
    drop(transition);
    assert!(host.audio().is_some());
    eprintln!("GUI held: {drops}/10000 drops");
    assert_eq!(drops, 0);
}

#[test]
fn vst3_aux_bounded() {
    use obs_vst3::filter::audio::FilterAudio;
    let mut filter = FilterAudio::new_direct(2, 4);
    let capture = filter.aux_capture();
    let count = alloc_count::allocs_during(|| {
        for _ in 0..512 {
            capture.push(1, &[&[1.; 4], &[2.; 4]]);
        }
        capture.clear();
        capture.push(2, &[&[1., 2.], &[3., 4.]]);
        filter.filter(2, &[&[0.; 4][..]; 2], true, |_, aux| {
            assert_eq!(aux.unwrap()[0], [1., 2., 0., 0.]);
        });
        capture.push(3, &[&[5.; 4], &[6.; 4]]);
        filter.filter(3, &[&[0.; 4][..]; 2], true, |_, aux| {
            assert_eq!(aux.unwrap()[1], [0., 0., 6., 6.]);
        });
    });
    eprintln!("capture and drain allocations: {count}");
    assert_eq!(count, 0);
}

#[test]
fn vst3_aux_wrap() {
    use obs_vst3::filter::audio::FilterAudio;
    let mut filter = FilterAudio::new_direct(2, 64);
    let capture = filter.aux_capture();
    let start = std::time::Instant::now();
    for i in 1..=4096 {
        let sample = i as f32;
        capture.push(i, &[&[sample; 63], &[-sample; 63]]);
        filter.filter(i, &[&[0.; 63][..]; 2], true, |_, aux| {
            let aux = aux.unwrap();
            assert_eq!(aux[0], [sample; 63]);
            assert_eq!(aux[1], [-sample; 63]);
        });
    }
    eprintln!("4096 stereo blocks of 63 frames: {:?}", start.elapsed());
}

#[test]
fn vst3_aux_disconnect_and_discontinuity() {
    use obs_vst3::filter::audio::FilterAudio;
    let mut filter = FilterAudio::new_direct(1, 4);
    let capture = filter.aux_capture();
    capture.push(1, &[&[1., 2.]]);
    filter.filter(1, &[&[0.; 4]], true, |_, aux| {
        assert_eq!(aux.unwrap()[0], [1., 2., 0., 0.]);
    });
    capture.push(2_000_000_000, &[&[3., 4.]]);
    capture.reset_timestamp();
    capture.push(1, &[&[5., 6., 7.]]);
    filter.filter(2, &[&[0.; 4]], true, |_, aux| {
        assert_eq!(aux.unwrap()[0], [3., 4., 5., 6.]);
    });
    capture.clear();
    filter.filter(3, &[&[0.; 4]], true, |_, aux| {
        assert_eq!(aux.unwrap()[0], [0.; 4]);
    });
}

#[test]
fn vst3_aux_concurrent_packets() {
    use obs_vst3::filter::audio::FilterAudio;
    let mut filter = FilterAudio::new_direct(2, 32);
    let capture = filter.aux_capture();
    let start = std::sync::Barrier::new(2);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            start.wait();
            for i in 1..=2048 {
                if i % 17 == 0 {
                    capture.clear();
                }
                let sample = i as f32;
                capture.push(i, &[&[sample; 32], &[-sample; 32]]);
            }
        });
        start.wait();
        for i in 1..=2048 {
            filter.filter(i, &[&[0.; 32][..]; 2], true, |_, aux| {
                let aux = aux.unwrap();
                let sample = aux[0][0];
                assert_eq!(aux[0], [sample; 32]);
                assert_eq!(aux[1], [-sample; 32]);
            });
        }
    });
}
