//! Tier 1: the five public source constructors over a recording model of
//! `obs_source_create_internal_entry()`, without FFI or unsafe code.
use obs_source::source_public_constructors::{
    CreateInternalArgs, LIBOBS_API_VER, SourcePublicConstructors, create, create_canvas,
    create_private, create_private_with_canvas, create_set_last_ver,
};

/// A handle by number; 0 is NULL.
type H = u8;
type Args = CreateInternalArgs<H, H, H>;

/// Records every call and returns `result`.
struct Model {
    calls: Vec<Args>,
    result: Option<u16>,
}

impl Model {
    fn new(result: Option<u16>) -> Self {
        Self {
            calls: Vec::new(),
            result,
        }
    }
}

impl SourcePublicConstructors for Model {
    type Str = H;
    type Data = H;
    type Canvas = H;
    type Source = Option<u16>;

    fn create_internal(&mut self, args: Args) -> Option<u16> {
        self.calls.push(args);
        self.result
    }
}

/// The handle values each argument takes: NULL and two distinct values.
const VALUES: [H; 3] = [0, 7, 200];

/// `LIBOBS_API_VER` is `MAKE_SEMANTIC_VERSION` of the three numbers in
/// `libobs/obs-config.h`, read here independently of the crate.
#[test]
fn api_version_matches_obs_config_h() {
    let header = include_str!("../../../../libobs/obs-config.h");
    let define = |name: &str| -> u32 {
        header
            .lines()
            .find_map(|line| {
                let rest = line.strip_prefix("#define ")?.strip_prefix(name)?;
                rest.trim().parse().ok()
            })
            .unwrap()
    };
    let expected = (define("LIBOBS_API_MAJOR_VER") << 24)
        | (define("LIBOBS_API_MINOR_VER") << 16)
        | define("LIBOBS_API_PATCH_VER");
    assert_eq!(LIBOBS_API_VER, expected);
    assert_ne!(LIBOBS_API_VER, 0);
}

#[test]
fn obs_source_create_is_public_on_no_canvas_with_its_hotkeys() {
    for id in VALUES {
        for name in VALUES {
            for settings in VALUES {
                for hotkeys in VALUES {
                    for result in [None, Some(3)] {
                        let mut model = Model::new(result);
                        assert_eq!(create(&mut model, id, name, settings, hotkeys), result);
                        assert_eq!(
                            model.calls,
                            [Args {
                                id,
                                name,
                                uuid: 0,
                                settings,
                                hotkey_data: hotkeys,
                                private: false,
                                last_obs_ver: LIBOBS_API_VER,
                                canvas: 0,
                            }]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn obs_source_create_private_is_private_with_no_hotkeys_or_canvas() {
    for id in VALUES {
        for name in VALUES {
            for settings in VALUES {
                for result in [None, Some(4)] {
                    let mut model = Model::new(result);
                    assert_eq!(create_private(&mut model, id, name, settings), result);
                    assert_eq!(
                        model.calls,
                        [Args {
                            id,
                            name,
                            uuid: 0,
                            settings,
                            hotkey_data: 0,
                            private: true,
                            last_obs_ver: LIBOBS_API_VER,
                            canvas: 0,
                        }]
                    );
                }
            }
        }
    }
}

#[test]
fn obs_source_create_canvas_is_public_on_the_given_canvas() {
    for canvas in VALUES {
        for id in VALUES {
            for name in VALUES {
                for settings in VALUES {
                    for hotkeys in VALUES {
                        let mut model = Model::new(Some(5));
                        assert_eq!(
                            create_canvas(&mut model, canvas, id, name, settings, hotkeys),
                            Some(5)
                        );
                        assert_eq!(
                            model.calls,
                            [Args {
                                id,
                                name,
                                uuid: 0,
                                settings,
                                hotkey_data: hotkeys,
                                private: false,
                                last_obs_ver: LIBOBS_API_VER,
                                canvas,
                            }]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn obs_source_create_private_with_canvas_is_private_on_the_given_canvas() {
    for canvas in VALUES {
        for id in VALUES {
            for name in VALUES {
                for settings in VALUES {
                    for result in [None, Some(6)] {
                        let mut model = Model::new(result);
                        assert_eq!(
                            create_private_with_canvas(&mut model, canvas, id, name, settings),
                            result
                        );
                        assert_eq!(
                            model.calls,
                            [Args {
                                id,
                                name,
                                uuid: 0,
                                settings,
                                hotkey_data: 0,
                                private: true,
                                last_obs_ver: LIBOBS_API_VER,
                                canvas,
                            }]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn obs_source_create_set_last_ver_passes_every_argument_through() {
    for canvas in VALUES {
        for uuid in VALUES {
            for hotkeys in VALUES {
                for private in [false, true] {
                    for last_obs_ver in [0, 1, LIBOBS_API_VER, LIBOBS_API_VER - 1, u32::MAX] {
                        let (id, name, settings) = (11, 12, 13);
                        let mut model = Model::new(Some(9));
                        assert_eq!(
                            create_set_last_ver(
                                &mut model,
                                canvas,
                                id,
                                name,
                                uuid,
                                settings,
                                hotkeys,
                                last_obs_ver,
                                private,
                            ),
                            Some(9)
                        );
                        assert_eq!(
                            model.calls,
                            [Args {
                                id,
                                name,
                                uuid,
                                settings,
                                hotkey_data: hotkeys,
                                private,
                                last_obs_ver,
                                canvas,
                            }]
                        );
                    }
                }
            }
        }
    }
}
