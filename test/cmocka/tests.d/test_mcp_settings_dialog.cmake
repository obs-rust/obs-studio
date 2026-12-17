# Tools -> MCP Server Settings dialog widget (obs-rust/obs-studio#7036):
# Verifies live status display, default IPC ON / HTTP OFF toggles, OpenCode
# local+remote / Claude Code / Cursor / VS Code config tabs, Copy Config,
# Apply + Regenerate Token callbacks, and bridge binary path resolution.
if(OS_LINUX AND (NOT DEFINED ENABLE_UI OR ENABLE_UI) AND (NOT DEFINED ENABLE_FRONTEND OR ENABLE_FRONTEND))
  find_package(Qt6 QUIET COMPONENTS Widgets Test)
endif()
