#pragma once

#include <stdbool.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

void obs_mcp_module_set_pointer(void *module);
bool obs_mcp_module_load(void);
void obs_mcp_module_unload(void);
char *obs_mcp_module_status_json(void);
char *obs_mcp_module_apply_settings(bool ipc_enabled, bool http_enabled, uint16_t http_port);
char *obs_mcp_module_regenerate_token(void);
char *obs_mcp_module_client_config_json(const char *client, const char *bridge_command);
void obs_mcp_module_free_string(char *ptr);

#ifdef __cplusplus
}
#endif
