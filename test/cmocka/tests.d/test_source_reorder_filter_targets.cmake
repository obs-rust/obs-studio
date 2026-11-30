# reorder_filter_targets (#6021), reached through obs_source_filter_set_index()
# and obs_source_filter_set_order(): every listed filter targets the next one,
# the last one the source; nothing else is written, and no target is written
# without a listed filter. Defined in ../build/test-graph.json.
