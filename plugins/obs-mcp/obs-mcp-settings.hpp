#pragma once

#include <QDialog>
#include <QString>

#include <cstdint>
#include <functional>

class QCheckBox;
class QLabel;
class QLineEdit;
class QPlainTextEdit;
class QPushButton;
class QSpinBox;
class QTabWidget;

struct OBSMcpBackendCallbacks {
	std::function<QString()> statusJson;
	std::function<QString(bool ipcEnabled, bool httpEnabled, uint16_t httpPort)> applySettings;
	std::function<QString()> regenerateToken;
	std::function<QString(const QString &clientId, const QString &bridgeCommand)> clientConfigJson;
	std::function<QString()> resolveBridgeCommand;
};

class OBSMcpSettingsDialog : public QDialog {
	Q_OBJECT

public:
	explicit OBSMcpSettingsDialog(OBSMcpBackendCallbacks callbacks, QWidget *parent = nullptr);

	void RefreshFromBackend();
	QString StatusText() const;
	QString ActiveClientConfigText() const;

	static QString ResolveInstalledBridgeCommand(const QString &appDir);

private slots:
	void OnApplyClicked();
	void OnRegenerateTokenClicked();
	void OnCopyEndpointClicked();
	void OnCopyTokenClicked();
	void OnToggleTokenVisibility(bool checked);
	void OnCopyActiveConfigClicked();
	void UpdateClientSnippets();

private:
	void BuildUi();
	void UpdateControlStates();

	OBSMcpBackendCallbacks backend;
	QLabel *statusLabel = nullptr;
	QLabel *errorLabel = nullptr;
	QCheckBox *ipcEnabledCheck = nullptr;
	QLineEdit *ipcEndpointEdit = nullptr;
	QPushButton *copyEndpointButton = nullptr;
	QCheckBox *httpEnabledCheck = nullptr;
	QSpinBox *httpPortSpin = nullptr;
	QLineEdit *httpUrlEdit = nullptr;
	QLineEdit *httpTokenEdit = nullptr;
	QPushButton *showTokenButton = nullptr;
	QPushButton *copyTokenButton = nullptr;
	QPushButton *regenerateTokenButton = nullptr;
	QTabWidget *clientTabs = nullptr;
	QPlainTextEdit *openCodeLocalEdit = nullptr;
	QPlainTextEdit *openCodeRemoteEdit = nullptr;
	QPlainTextEdit *claudeCodeEdit = nullptr;
	QPlainTextEdit *cursorEdit = nullptr;
	QPlainTextEdit *vsCodeEdit = nullptr;
	QPushButton *copyConfigButton = nullptr;
	QPushButton *applyButton = nullptr;
};
