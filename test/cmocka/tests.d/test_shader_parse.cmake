# Characterization of the shader parser's entry, parameter and function steps
# through the real libobs (#1785): shader_parse() on a shader's text, then the
# params, funcs (with their params and where start/end point), structs and
# samplers it kept and the parse errors, written out and compared whole, for
# well-formed text, malformed text and text cut short inside each step. No
# display and no graphics context, so it runs on every platform. Target and
# test are declared in ../build/test-graph.d.
