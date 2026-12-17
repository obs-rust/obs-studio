#include "plugins/obs-mcp/build/obs-mcp.plugin.pch.hpp"

OBS_DECLARE_MODULE()

namespace {

QPointer<OBSMcpSettingsDialog> g_settingsDialog;

QString TakeRustString(char *raw)
{
	if (!raw) {
		return QString();
	}
	QString out = QString::fromUtf8(raw);
	obs_mcp_module_free_string(raw);
	return out;
}

OBSMcpBackendCallbacks MakeCallbacks()
{
	OBSMcpBackendCallbacks cb;
	cb.statusJson = []() {
		return TakeRustString(obs_mcp_module_status_json());
	};
	cb.applySettings = [](bool ipcEnabled, bool httpEnabled, uint16_t httpPort) {
		return TakeRustString(obs_mcp_module_apply_settings(ipcEnabled, httpEnabled, httpPort));
	};
	cb.regenerateToken = []() {
		return TakeRustString(obs_mcp_module_regenerate_token());
	};
	cb.clientConfigJson = [](const QString &clientId, const QString &bridgeCommand) {
		const QByteArray c = clientId.toUtf8();
		const QByteArray b = bridgeCommand.toUtf8();
		return TakeRustString(obs_mcp_module_client_config_json(c.constData(), b.constData()));
	};
	cb.resolveBridgeCommand = []() {
		return OBSMcpSettingsDialog::ResolveInstalledBridgeCommand(QCoreApplication::applicationDirPath());
	};
	return cb;
}

void OpenMcpSettingsDialog(void *)
{
	auto *parent = static_cast<QWidget *>(obs_frontend_get_main_window());
	if (!g_settingsDialog) {
		g_settingsDialog = new OBSMcpSettingsDialog(MakeCallbacks(), parent);
		g_settingsDialog->setAttribute(Qt::WA_DeleteOnClose, true);
	}
	g_settingsDialog->RefreshFromBackend();
	g_settingsDialog->show();
	g_settingsDialog->raise();
	g_settingsDialog->activateWindow();
}

} // namespace

const char *obs_module_name(void)
{
	return "OBS MCP Server";
}

const char *obs_module_description(void)
{
	return "Built-in owner-only MCP server and opt-in loopback HTTP transport for OBS Studio Rust";
}

bool obs_module_load(void)
{
	obs_mcp_module_set_pointer(obs_current_module());
	const bool started = obs_mcp_module_load();
	if (!started) {
		blog(LOG_WARNING,
		     "[obs-mcp] MCP server did not auto-start (configure in Tools -> MCP Server Settings)");
	}
	obs_frontend_add_tools_menu_item("MCP Server Settings", OpenMcpSettingsDialog, nullptr);
	return true;
}

void obs_module_unload(void)
{
	if (g_settingsDialog) {
		g_settingsDialog->close();
		g_settingsDialog = nullptr;
	}
	obs_mcp_module_unload();
}
