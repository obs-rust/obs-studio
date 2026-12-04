# obs_scene_enum_items() (#6066): walks a scene's items in order under the
# scene's lock, holding a reference on each, passing the scene and the param;
# NULL scene or callback calls nothing, false stops the walk, a group's items
# are not visited. Defined in ../build/test-graph.json.
