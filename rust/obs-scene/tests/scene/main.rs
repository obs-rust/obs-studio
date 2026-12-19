//! obs-scene integration tests, one module per extracted C file.

mod add_internal;
mod add_internal_parity;
mod atomic_update;
mod atomic_update_parity;
mod audio_actions;
mod audio_actions_parity;
mod audio_mix;
mod audio_mix_parity;
mod audio_window;
mod audio_window_parity;
mod blend;
mod bounds;
mod color_space;
mod color_space_parity;
mod coords;
mod crop;
mod crop_parity;
mod extent;
mod extent_parity;
mod from_source;
mod from_source_parity;
mod group_enum;
mod group_enum_parity;
mod item_addref;
mod item_addref_parity;
mod item_audio_actions;
mod item_audio_actions_parity;
mod item_defer_update;
mod item_defer_update_parity;
mod item_do_transition;
mod item_do_transition_parity;
mod item_force_update_transform;
mod item_force_update_transform_parity;
mod item_group_add_remove;
mod item_group_add_remove_parity;
mod item_id;
mod item_id_parity;
mod item_init_hotkeys;
mod item_init_hotkeys_parity;
mod item_link;
mod item_names;
mod item_names_parity;
mod item_order;
mod item_order_parity;
mod item_parent_getter;
mod item_parent_getter_parity;
mod item_parent_group;
mod item_parent_group_parity;
mod item_private_settings;
mod item_private_settings_parity;
mod item_release;
mod item_release_parity;
mod item_remove;
mod item_remove_internal;
mod item_remove_internal_parity;
mod item_remove_parity;
mod item_set_visibility;
mod item_set_visibility_parity;
mod item_set_visible;
mod item_set_visible_parity;
mod item_transform;
mod item_transform_parity;
mod item_transform_update;
mod item_transform_update_parity;
mod item_ungroup;
mod item_ungroup_parity;
mod kind;
mod kind_parity;
mod remove_all_items;
mod remove_all_items_parity;
mod render_plan;
mod render_plan_parity;
mod scene_add;
mod scene_add_group;
mod scene_add_group_parity;
mod scene_add_parity;
mod scene_audio_render;
mod scene_audio_render_parity;
mod scene_dimensions;
mod scene_dimensions_parity;
mod scene_duplicate;
mod scene_duplicate_parity;
mod scene_enum_items;
mod scene_enum_items_parity;
mod scene_enum_sources;
mod scene_enum_sources_parity;
mod scene_insert_group;
mod scene_insert_group_parity;
mod scene_item_render;
mod scene_item_render_parity;
mod scene_item_texture;
mod scene_item_texture_parity;
mod scene_load;
mod scene_load_parity;
mod scene_prune_sources;
mod scene_prune_sources_parity;
mod scene_reorder_check;
mod scene_reorder_check_parity;
mod scene_reorder_items;
mod scene_reorder_items2;
mod scene_reorder_items2_parity;
mod scene_reorder_items_parity;
mod scene_resize;
mod scene_resize_parity;
mod scene_save;
mod scene_save_parity;
mod scene_size;
mod scene_size_parity;
mod scene_type_create;
mod scene_type_create_parity;
mod scene_video_render;
mod scene_video_render_parity;
mod scene_video_tick;
mod scene_video_tick_parity;
mod scene_would_recurse;
mod scene_would_recurse_parity;
mod sceneitem_save_add;
mod sceneitem_save_add_parity;
mod source_getters;
mod source_getters_parity;
mod source_type_queries;
mod source_type_queries_parity;
mod transform_update;
mod transform_update_parity;
mod update_transforms;
mod update_transforms_parity;

mod bounds_place;
mod bounds_place_parity;
mod duplicate_item_data;
mod duplicate_item_data_parity;
mod group_item_transform;
mod group_item_transform_parity;
mod group_queries;
mod group_queries_parity;
mod group_resize_defer;
mod group_resize_defer_parity;
mod group_transform;
mod group_transform_parity;

mod item_state_getters;

mod item_state_getters_parity;

mod item_render_getters;

mod item_bounds_getters;
mod item_render_getters_parity;

mod item_bounds_getters_parity;
mod item_info_getters;
mod item_info_getters_parity;
mod item_matrix_getters;
mod item_matrix_getters_parity;
mod item_scale_getter;
mod item_scale_getter_parity;

mod item_transform_getters;

mod item_alignment_setter;
mod item_bounds_setters;
mod item_crop_getter;
mod item_crop_setter;
mod item_set_info2;
#[allow(unsafe_code)]
mod item_transform_getters_parity;

mod item_alignment_setter_parity;
mod item_bounds_setters_parity;
mod item_crop_getter_parity;
mod item_crop_setter_parity;
mod item_set_info2_parity;

mod item_transition_getters;

mod item_transition_getters_parity;
mod item_transition_setters;
mod item_transition_setters_parity;
mod item_transition_stop;
mod item_transition_stop_parity;

mod item_get_group;
mod item_get_group_parity;
mod item_group_scene;
mod item_group_scene_parity;
mod item_hotkeys;
mod item_hotkeys_parity;
mod item_order_position;
mod item_order_position_parity;
mod item_set_order;
mod item_set_order_parity;
mod item_set_order_position;
mod item_set_order_position_parity;
mod item_visible;
mod item_visible_parity;

mod item_blending_method;
mod item_blending_method_parity;
mod item_blending_mode;
mod item_blending_mode_parity;
mod item_locked_setter;
mod item_locked_setter_parity;
mod item_scale_filter;
mod item_scale_filter_parity;
mod item_transition_serialization;

mod item_transition_serialization_parity;
mod lookup;

mod lookup_parity;
mod move_item_state;
mod move_item_state_parity;

mod item_select;
mod item_select_parity;

mod create;
mod create_parity;
mod refs;
mod refs_parity;

mod transform_states;
mod transform_states_parity;

mod item_xform_setters;
mod item_xform_setters_parity;
