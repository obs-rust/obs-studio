# obs_sceneitem_save() and obs_sceneitems_add() (#6045): save items (a group
# with its children first, as backups) into an obs_data_array_t and add them
# back in array order, each with one "item_add"; elements whose source is
# missing and group backups are skipped. Defined in ../build/test-graph.json.
