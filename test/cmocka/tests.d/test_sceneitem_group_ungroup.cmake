# obs_sceneitem_group_ungroup() and obs_sceneitem_group_ungroup2() (#6053):
# a group's items come back to its scene in order, where the group was, with
# their transform, visibility and lock; one "item_remove" for the group, and
# "refresh" from ungroup2 only when asked. Defined in ../build/test-graph.json.
