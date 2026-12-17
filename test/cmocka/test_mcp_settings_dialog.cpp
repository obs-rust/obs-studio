/* Qt offscreen widget test for OBSMcpSettingsDialog (#7036):
 * Verifies live status display, IPC default ON / HTTP default OFF controls,
 * OpenCode/Claude/Cursor/VS Code config tabs, Copy Config clipboard copy,
 * Apply callback + status refresh, and Regenerate Token flow. */

#include <QApplication>
#include <QCheckBox>
#include <QClipboard>
#include <QDir>
#include <QFile>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QLineEdit>
#include <QPushButton>
#include <QSpinBox>
#include <QTabWidget>
#include <QTemporaryDir>
#include <QTest>

#include "plugins/obs-mcp/obs-mcp-settings.hpp"

#include <stdarg.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

struct MockBackend {
	bool ipcEnabled = true;
	bool ipcRunning = true;
	bool httpEnabled = false;
	bool httpRunning = false;
	uint16_t httpPort = 4456;
	QString ipcEndpoint = QStringLiteral("/run/user/1000/obs-studio-rust/control.sock");
	QString httpToken = QStringLiteral("0123456789abcdef0123456789abcdef");
	int applyCalls = 0;
	int regenCalls = 0;

	OBSMcpBackendCallbacks callbacks()
	{
		OBSMcpBackendCallbacks cb;
		cb.statusJson = [this]() {
			QJsonObject o;
			o.insert("loaded", true);
			o.insert("ipc_enabled", ipcEnabled);
			o.insert("ipc_running", ipcRunning);
			o.insert("ipc_endpoint", ipcEndpoint);
			o.insert("http_enabled", httpEnabled);
			o.insert("http_running", httpRunning);
			o.insert("http_port", static_cast<int>(httpPort));
			o.insert("http_url", QStringLiteral("http://127.0.0.1:%1/mcp").arg(httpPort));
			o.insert("http_token", httpToken);
			return QString::fromUtf8(QJsonDocument(o).toJson(QJsonDocument::Compact));
		};
		cb.applySettings = [this](bool ipc, bool http, uint16_t port) {
			applyCalls++;
			ipcEnabled = ipc;
			ipcRunning = ipc;
			httpEnabled = http;
			httpRunning = http;
			httpPort = port;
			return QString();
		};
		cb.regenerateToken = [this]() {
			regenCalls++;
			httpToken = QStringLiteral("fedcba9876543210fedcba9876543210");
			return httpToken;
		};
		cb.clientConfigJson = [this](const QString &client, const QString &bridge) {
			if (client == QStringLiteral("opencode-remote")) {
				return QStringLiteral(
					       "{\"mcp\":{\"obs-studio-rust\":{\"type\":\"remote\",\"url\":\"http://127.0.0.1:%1/mcp\",\"headers\":{\"Authorization\":\"Bearer %2\"}}}}")
					.arg(httpPort)
					.arg(httpToken);
			}
			if (client == QStringLiteral("vscode")) {
				return QStringLiteral(
					       "{\"servers\":{\"obs-studio-rust\":{\"type\":\"stdio\",\"command\":\"%1\",\"args\":[\"--mcp-attach\"]}}}")
					.arg(bridge);
			}
			return QStringLiteral(
				       "{\"mcp\":{\"obs-studio-rust\":{\"type\":\"local\",\"command\":[\"%1\",\"--mcp-attach\"]}}}")
				.arg(bridge);
		};
		cb.resolveBridgeCommand = []() {
			return QStringLiteral("/usr/bin/obs-studio-rust");
		};
		return cb;
	}
};

struct Fixture {
	MockBackend mock;
	OBSMcpSettingsDialog *dialog = nullptr;
};

static int setup(void **state)
{
	auto *f = new Fixture;
	f->dialog = new OBSMcpSettingsDialog(f->mock.callbacks());
	*state = f;
	return 0;
}

static int teardown(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	delete f->dialog;
	delete f;
	*state = nullptr;
	QCoreApplication::processEvents();
	return 0;
}

static void initial_state_shows_running_ipc_and_disabled_http(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	assert_true(f->dialog->StatusText().contains("Running (Local IPC)"));
	auto *ipcCheck = f->dialog->findChild<QCheckBox *>("mcpIpcEnabledCheck");
	auto *httpCheck = f->dialog->findChild<QCheckBox *>("mcpHttpEnabledCheck");
	auto *portSpin = f->dialog->findChild<QSpinBox *>("mcpHttpPortSpin");
	auto *epEdit = f->dialog->findChild<QLineEdit *>("mcpIpcEndpointEdit");
	assert_non_null(ipcCheck);
	assert_non_null(httpCheck);
	assert_non_null(portSpin);
	assert_non_null(epEdit);
	assert_true(ipcCheck->isChecked());
	assert_false(httpCheck->isChecked());
	assert_false(portSpin->isEnabled());
	assert_true(epEdit->text().contains("control.sock"));
}

static void tabs_and_copy_config_produce_valid_opencode_json(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	auto *tabs = f->dialog->findChild<QTabWidget *>("mcpClientTabs");
	auto *copyBtn = f->dialog->findChild<QPushButton *>("mcpCopyConfigButton");
	assert_non_null(tabs);
	assert_non_null(copyBtn);
	assert_int_equal(tabs->count(), 5);

	// Tab 0: OpenCode (Local)
	tabs->setCurrentIndex(0);
	const QString localText = f->dialog->ActiveClientConfigText();
	assert_true(localText.contains("--mcp-attach"));
	assert_true(localText.contains("/usr/bin/obs-studio-rust"));
	QTest::mouseClick(copyBtn, Qt::LeftButton);
	assert_true(QGuiApplication::clipboard()->text().contains("--mcp-attach"));

	// Tab 1: OpenCode (HTTP)
	tabs->setCurrentIndex(1);
	const QString remoteText = f->dialog->ActiveClientConfigText();
	assert_true(remoteText.contains("http://127.0.0.1:4456/mcp"));
	assert_true(remoteText.contains("Bearer 0123456789abcdef"));
}

static void enabling_http_and_applying_updates_status_and_regenerates_token(void **state)
{
	auto *f = static_cast<Fixture *>(*state);
	auto *httpCheck = f->dialog->findChild<QCheckBox *>("mcpHttpEnabledCheck");
	auto *portSpin = f->dialog->findChild<QSpinBox *>("mcpHttpPortSpin");
	auto *applyBtn = f->dialog->findChild<QPushButton *>("mcpApplyButton");
	auto *regenBtn = f->dialog->findChild<QPushButton *>("mcpRegenerateTokenButton");
	assert_non_null(httpCheck);
	assert_non_null(portSpin);
	assert_non_null(applyBtn);
	assert_non_null(regenBtn);

	httpCheck->setChecked(true);
	assert_true(portSpin->isEnabled());
	portSpin->setValue(4477);
	QTest::mouseClick(applyBtn, Qt::LeftButton);

	assert_int_equal(f->mock.applyCalls, 1);
	assert_true(f->mock.httpEnabled);
	assert_int_equal(f->mock.httpPort, 4477);
	assert_true(f->dialog->StatusText().contains("Loopback HTTP"));

	QTest::mouseClick(regenBtn, Qt::LeftButton);
	assert_int_equal(f->mock.regenCalls, 1);
	auto *tabs = f->dialog->findChild<QTabWidget *>("mcpClientTabs");
	tabs->setCurrentIndex(1);
	assert_true(f->dialog->ActiveClientConfigText().contains("fedcba9876543210"));
}

static void resolves_installed_bridge_binary_when_present(void **state)
{
	(void)state;
	qunsetenv("APPIMAGE");
	QTemporaryDir tmp;
	assert_true(tmp.isValid());
	assert_true(OBSMcpSettingsDialog::ResolveInstalledBridgeCommand(tmp.path()) ==
		    QStringLiteral("obs-studio-rust"));

	const QString binary = QDir(tmp.path()).filePath(QStringLiteral("obs-studio-rust"));
	QFile f(binary);
	assert_true(f.open(QIODevice::WriteOnly));
	f.close();
	assert_true(OBSMcpSettingsDialog::ResolveInstalledBridgeCommand(tmp.path()).endsWith("obs-studio-rust"));

	// macOS ships obs-studio-rust-cli alongside OBS-Studio-Rust (avoiding APFS
	// case-insensitive collision); it must be preferred when present.
	const QString macCli = QDir(tmp.path()).filePath(QStringLiteral("obs-studio-rust-cli"));
	QFile macFile(macCli);
	assert_true(macFile.open(QIODevice::WriteOnly));
	macFile.close();
	assert_true(OBSMcpSettingsDialog::ResolveInstalledBridgeCommand(tmp.path()).endsWith("obs-studio-rust-cli"));

	// AppImage sets APPIMAGE to the stable outer file path (not the ephemeral
	// /tmp/.mount_* directory).
	const QString appimagePath = QDir(tmp.path()).filePath(QStringLiteral("OBS-Studio-Rust.AppImage"));
	QFile appimageFile(appimagePath);
	assert_true(appimageFile.open(QIODevice::WriteOnly));
	appimageFile.close();
	qputenv("APPIMAGE", appimagePath.toUtf8());
	assert_true(
		OBSMcpSettingsDialog::ResolveInstalledBridgeCommand(tmp.path()).endsWith("OBS-Studio-Rust.AppImage"));
	qunsetenv("APPIMAGE");
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test_setup_teardown(initial_state_shows_running_ipc_and_disabled_http, setup, teardown),
		cmocka_unit_test_setup_teardown(tabs_and_copy_config_produce_valid_opencode_json, setup, teardown),
		cmocka_unit_test_setup_teardown(enabling_http_and_applying_updates_status_and_regenerates_token, setup,
						teardown),
		cmocka_unit_test_setup_teardown(resolves_installed_bridge_binary_when_present, setup, teardown),
	};
	if (argc > 1) {
		cmocka_set_test_filter(argv[1]);
	}
	return cmocka_run_group_tests(tests, NULL, NULL);
}
