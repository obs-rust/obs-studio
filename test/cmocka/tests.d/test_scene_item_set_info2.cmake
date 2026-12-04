# obs_sceneitem_set_info2() (#6027): every field for relative and absolute
# items, read back through obs_sceneitem_get_info2() and the single getters;
# a non-finite scale is skipped, an out-of-range bounds type stores
# OBS_BOUNDS_NONE, NULL item or info does nothing. Defined in
# ../build/test-graph.json.
