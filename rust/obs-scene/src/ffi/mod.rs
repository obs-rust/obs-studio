//! C ABI shims, one module per C file.
pub mod atomic_update;
pub mod color_space;
pub mod duplicate_item_data;
pub mod from_source;
pub mod group_enum;
pub mod group_item_transform;
pub mod group_queries;
pub mod group_resize_defer;
pub mod item_addref;
pub mod item_audio_actions;
pub mod item_coords;
pub mod item_defer_update;
pub mod item_do_transition;
pub mod item_force_update_transform;
pub mod item_group_add_remove;
pub mod item_id;
pub mod item_init_hotkeys;
pub mod item_parent_getter;
pub mod item_parent_group;
pub mod item_private_settings;
pub mod item_release;
pub mod item_remove;
pub mod item_remove_internal;
pub mod item_set_visibility;
pub mod item_set_visible;
pub mod item_transform_update;
pub mod item_ungroup;
pub mod kind;

pub mod add_internal;
pub mod audio_render;
pub mod canvas_size;
pub mod remove_all_items;
pub mod scene_add;
pub mod scene_add_group;
pub mod scene_audio_actions;
pub mod scene_audio_mix;
pub mod scene_audio_window;
pub mod scene_blend;
pub mod scene_bounds;
pub mod scene_coords;
pub mod scene_crop;
pub mod scene_destroy;
pub mod scene_dimensions;
pub mod scene_duplicate;
pub mod scene_enum_items;
pub mod scene_enum_sources;
pub mod scene_extent;
pub mod scene_group_transform;
pub mod scene_insert_group;
pub mod scene_item_names;
pub mod scene_item_order;
pub mod scene_item_render;
pub mod scene_item_texture;
pub mod scene_item_transform;
pub mod scene_load;
pub mod scene_prune_sources;
pub mod scene_render_plan;
pub mod scene_reorder_check;
pub mod scene_reorder_items;
pub mod scene_reorder_items2;
pub mod scene_resize;
pub mod scene_save;
pub mod scene_signals;
pub mod scene_size;
pub mod scene_transform_update;
pub mod scene_type_create;
pub mod scene_video_tick;
pub mod scene_would_recurse;
pub mod sceneitem_save_add;
pub mod source_getters;
pub mod source_predicates;
pub mod source_type_queries;
pub mod update_transforms;
pub mod video_render;

pub mod scene_bounds_place;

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
pub mod item_link;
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
