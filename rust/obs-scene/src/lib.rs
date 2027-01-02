//! Rust ports of the units extracted from `libobs/obs-scene.c`, one module
//! per file: `libobs/obs-scene-bounds.c.h`, `libobs/obs-scene-blend.c.h`,
//! `libobs/obs-scene-bounds-place.c.h`, `libobs/obs-scene-coords.c.h`,
//! `libobs/obs-scene-group-transform.c.h`,
//! `libobs/obs-scene-audio-actions.c.h` and its item side,
//! `libobs/obs-scene-item-audio-actions.c.h`,
//! `libobs/obs-scene-item-hotkeys.c.h` (the show and hide callbacks of a
//! scene item's visibility hotkey pair and the rename handler that rewrites
//! their descriptions), `libobs/obs-scene-extent.c.h`,
//! `libobs/obs-scene-crop.c.h`, `libobs/obs-scene-render-plan.c.h` (the
//! per-item render decisions of `render_item` and `render_item_texture`),
//! `libobs/obs-scene-item-names.c.h` (the scene item save/load names and
//! coordinate keys of `scene_load_item` and `scene_save_item`),
//! `libobs/obs-scene-audio-window.c.h` (the audio window decisions of
//! `scene_audio_render`: the source each item is read from, the tick's
//! earliest timestamp, and each item's frames),
//! `libobs/obs-scene-item-transform.c.h` (the steps of
//! `compute_item_transform`: the crop and cropped size, the bounds test,
//! the draw and box matrices, and the box scale),
//! `libobs/obs-scene-audio-mix.c.h` (the two mix kernels of
//! `scene_audio_render`: an item's audio added into a scene mix, with or
//! without its gain buffer),
//! `libobs/obs-scene-item-order.c.h` (the order, reorder and group
//! membership decisions: where a moved item goes, the reorder checks and
//! group runs, and the group add and remove gates),
//! `libobs/obs-scene-transform-update.c.h` (the transform update decisions of
//! `scene_video_render` and `update_transforms_and_prune_sources`: the scene
//! size step and whether an item is updated),
//! `libobs/obs-scene-color-space.c.h` (the scene's video color space
//! callback), `libobs/obs-scene-item-crop-setter.c.h` (the scene item
//! crop setter) and `libobs/obs-scene-item-bounds-setters.c.h` (the scene
//! item bounds setters and their bounds type check).
//!
//! The safe cores are [`bounds`], [`bounds_place`], [`blend`], [`coords`],
//! [`group_transform`], [`audio_actions`], [`item_audio_actions`],
//! [`item_hotkeys`], [`audio_window`], [`audio_mix`], [`extent`],
//! [`crop`], [`render_plan`], [`item_names`], [`item_order`],
//! [`item_transform`], [`transform_update`], [`color_space`],
//! [`item_crop_setter`] and [`item_bounds_setters`]. The C ABI shims live in
//! [`ffi`].

#![deny(unsafe_code)]

pub mod add_internal;
pub mod atomic_update;
pub mod audio_actions;
pub mod audio_mix;
pub mod audio_window;
pub mod blend;
pub mod bounds;
pub mod bounds_place;
pub mod canvas_size;
pub mod color_space;
pub mod coords;
pub mod crop;
pub mod duplicate_item_data;
pub mod extent;
pub mod from_source;
pub mod group_enum;
pub mod group_item_transform;
pub mod group_queries;
pub mod group_resize_defer;
pub mod group_transform;
pub mod item_addref;
pub mod item_audio_actions;
pub mod item_coords;
pub mod item_defer_update;
pub mod item_do_transition;
pub mod item_force_update_transform;
pub mod item_group_add_remove;
pub mod item_id;
pub mod item_init_hotkeys;
pub mod item_link;
pub mod item_names;
pub mod item_order;
pub mod item_parent_getter;
pub mod item_parent_group;
pub mod item_private_settings;
pub mod item_release;
pub mod item_remove;
pub mod item_remove_internal;
pub mod item_set_visibility;
pub mod item_set_visible;
pub mod item_transform;
pub mod item_transform_update;
pub mod item_ungroup;
pub mod kind;
mod platform;
pub mod remove_all_items;
pub mod render_plan;
pub mod scene_add;
pub mod scene_add_group;
pub mod scene_audio_render;
pub mod scene_destroy;
pub mod scene_dimensions;
pub mod scene_duplicate;
pub mod scene_enum_items;
pub mod scene_enum_sources;
pub mod scene_insert_group;
pub mod scene_item_render;
pub mod scene_item_texture;
pub mod scene_load;
pub mod scene_prune_sources;
pub mod scene_reorder_check;
pub mod scene_reorder_items;
pub mod scene_reorder_items2;
pub mod scene_resize;
pub mod scene_save;
pub mod scene_signals;
pub mod scene_size;
pub mod scene_type_create;
pub mod scene_video_render;
pub mod scene_video_tick;
pub mod scene_would_recurse;
pub mod sceneitem_save_add;
pub mod source_getters;
pub mod source_predicates;
pub mod source_type_queries;
pub mod transform_update;
pub mod update_transforms;

#[allow(unsafe_code)]
pub mod ffi;

pub mod item_state;
pub mod item_state_getters;

pub mod item_bounds_getters;
pub mod item_info_getters;
pub mod item_matrix_getters;
pub mod item_render_getters;
pub mod item_scale_getter;

pub mod item_alignment_setter;
pub mod item_bounds_setters;
pub mod item_crop_getter;
pub mod item_crop_setter;
pub mod item_set_info2;
pub mod item_transform_getters;

pub mod item_transition_getters;
pub mod item_transition_setters;
pub mod item_transition_stop;

pub mod item_get_group;
pub mod item_group_scene;
pub mod item_hotkeys;
pub mod item_order_position;
pub mod item_set_order;
pub mod item_set_order_position;
pub mod item_visible;

pub mod item_blending_method;
pub mod item_blending_mode;
pub mod item_locked_setter;
pub mod item_scale_filter;
pub mod item_transition_serialization;
pub mod lookup;
pub mod move_item_state;

pub mod item_select;

pub mod create;
pub mod refs;

pub mod transform_states;

pub mod item_xform_setters;
