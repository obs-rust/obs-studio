# obs_sceneitem_remove() (#6039): takes an item out of its scene under the
# scene's video and audio mutexes, signals "item_remove" once, then releases
# the scene's reference after both mutexes are free; an item already removed
# is left alone. Defined in ../build/test-graph.json.
