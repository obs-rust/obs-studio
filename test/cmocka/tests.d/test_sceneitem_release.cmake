# obs_sceneitem_release() and its destroy at the last reference (#6029): NULL
# does nothing; only the release that takes the count to 0 destroys; the
# destroy frees the texrender and audio actions and gives back the source,
# transitions, private settings, hotkey pair and rename handler. Defined in
# ../build/test-graph.json.
