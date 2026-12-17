#include "plugins/obs-mcp/build/obs-mcp.settings.pch.hpp"

namespace {

constexpr int kMinHttpPort = 1024;
constexpr int kMaxHttpPort = 65535;
constexpr int kDefaultHttpPort = 4456;

QPlainTextEdit *MakeSnippetEditor(QWidget *parent)
{
	auto *edit = new QPlainTextEdit(parent);
	edit->setReadOnly(true);
	edit->setLineWrapMode(QPlainTextEdit::NoWrap);
	edit->setMinimumHeight(140);
	QFont mono = QFontDatabase::systemFont(QFontDatabase::FixedFont);
	edit->setFont(mono);
	return edit;
}

void CopyToClipboard(const QString &text)
{
	if (QClipboard *cb = QGuiApplication::clipboard()) {
		cb->setText(text);
	}
}

} // namespace

QString OBSMcpSettingsDialog::ResolveInstalledBridgeCommand(const QString &appDir)
{
	const QString appimage = qEnvironmentVariable("APPIMAGE");
	if (!appimage.isEmpty() && QFileInfo::exists(appimage)) {
		return QDir::toNativeSeparators(appimage);
	}
	if (!appDir.isEmpty()) {
		const QDir dir(appDir);
		for (const char *name : {"obs-studio-rust.exe", "obs-studio-rust-cli", "obs-studio-rust"}) {
			const QString candidate = dir.filePath(QString::fromLatin1(name));
			if (QFileInfo::exists(candidate)) {
				return QDir::toNativeSeparators(candidate);
			}
		}
	}
	return QStringLiteral("obs-studio-rust");
}

OBSMcpSettingsDialog::OBSMcpSettingsDialog(OBSMcpBackendCallbacks callbacks, QWidget *parent)
	: QDialog(parent),
	  backend(std::move(callbacks))
{
	setWindowTitle(QStringLiteral("MCP Server Settings"));
	setMinimumWidth(620);
	BuildUi();
	RefreshFromBackend();
}

void OBSMcpSettingsDialog::BuildUi()
{
	auto *root = new QVBoxLayout(this);

	auto *statusRow = new QHBoxLayout();
	statusRow->addWidget(new QLabel(QStringLiteral("Status:"), this));
	statusLabel = new QLabel(QStringLiteral("Stopped"), this);
	statusLabel->setObjectName(QStringLiteral("mcpStatusLabel"));
	QFont bold = statusLabel->font();
	bold.setBold(true);
	statusLabel->setFont(bold);
	statusRow->addWidget(statusLabel, 1);
	root->addLayout(statusRow);

	errorLabel = new QLabel(this);
	errorLabel->setObjectName(QStringLiteral("mcpErrorLabel"));
	errorLabel->setWordWrap(true);
	errorLabel->hide();
	root->addWidget(errorLabel);

	auto *ipcGroup = new QGroupBox(QStringLiteral("Local IPC Server (Owner-Only, No Network Port)"), this);
	auto *ipcLayout = new QFormLayout(ipcGroup);
	ipcEnabledCheck = new QCheckBox(QStringLiteral("Enable local MCP socket / named pipe (recommended)"), ipcGroup);
	ipcEnabledCheck->setObjectName(QStringLiteral("mcpIpcEnabledCheck"));
	ipcLayout->addRow(ipcEnabledCheck);

	auto *epRow = new QHBoxLayout();
	ipcEndpointEdit = new QLineEdit(ipcGroup);
	ipcEndpointEdit->setObjectName(QStringLiteral("mcpIpcEndpointEdit"));
	ipcEndpointEdit->setReadOnly(true);
	copyEndpointButton = new QPushButton(QStringLiteral("Copy"), ipcGroup);
	connect(copyEndpointButton, &QPushButton::clicked, this, &OBSMcpSettingsDialog::OnCopyEndpointClicked);
	epRow->addWidget(ipcEndpointEdit, 1);
	epRow->addWidget(copyEndpointButton);
	ipcLayout->addRow(QStringLiteral("Endpoint:"), epRow);
	root->addWidget(ipcGroup);

	auto *httpGroup = new QGroupBox(QStringLiteral("Loopback HTTP Transport (Opt-In, 127.0.0.1 Only)"), this);
	auto *httpLayout = new QFormLayout(httpGroup);
	httpEnabledCheck = new QCheckBox(
		QStringLiteral("Enable loopback Streamable HTTP server (for URL-based clients)"), httpGroup);
	httpEnabledCheck->setObjectName(QStringLiteral("mcpHttpEnabledCheck"));
	connect(httpEnabledCheck, &QCheckBox::toggled, this, &OBSMcpSettingsDialog::UpdateControlStates);
	httpLayout->addRow(httpEnabledCheck);

	httpPortSpin = new QSpinBox(httpGroup);
	httpPortSpin->setObjectName(QStringLiteral("mcpHttpPortSpin"));
	httpPortSpin->setRange(kMinHttpPort, kMaxHttpPort);
	httpPortSpin->setValue(kDefaultHttpPort);
	httpLayout->addRow(QStringLiteral("Port:"), httpPortSpin);

	httpUrlEdit = new QLineEdit(httpGroup);
	httpUrlEdit->setObjectName(QStringLiteral("mcpHttpUrlEdit"));
	httpUrlEdit->setReadOnly(true);
	httpLayout->addRow(QStringLiteral("URL:"), httpUrlEdit);

	auto *tokenRow = new QHBoxLayout();
	httpTokenEdit = new QLineEdit(httpGroup);
	httpTokenEdit->setObjectName(QStringLiteral("mcpHttpTokenEdit"));
	httpTokenEdit->setReadOnly(true);
	httpTokenEdit->setEchoMode(QLineEdit::Password);
	showTokenButton = new QPushButton(QStringLiteral("Show"), httpGroup);
	showTokenButton->setCheckable(true);
	connect(showTokenButton, &QPushButton::toggled, this, &OBSMcpSettingsDialog::OnToggleTokenVisibility);
	copyTokenButton = new QPushButton(QStringLiteral("Copy"), httpGroup);
	connect(copyTokenButton, &QPushButton::clicked, this, &OBSMcpSettingsDialog::OnCopyTokenClicked);
	regenerateTokenButton = new QPushButton(QStringLiteral("Regenerate"), httpGroup);
	regenerateTokenButton->setObjectName(QStringLiteral("mcpRegenerateTokenButton"));
	connect(regenerateTokenButton, &QPushButton::clicked, this, &OBSMcpSettingsDialog::OnRegenerateTokenClicked);
	tokenRow->addWidget(httpTokenEdit, 1);
	tokenRow->addWidget(showTokenButton);
	tokenRow->addWidget(copyTokenButton);
	tokenRow->addWidget(regenerateTokenButton);
	httpLayout->addRow(QStringLiteral("Bearer Token:"), tokenRow);
	root->addWidget(httpGroup);

	auto *clientGroup = new QGroupBox(QStringLiteral("Client Configuration (Paste into your AI client)"), this);
	auto *clientLayout = new QVBoxLayout(clientGroup);
	clientTabs = new QTabWidget(clientGroup);
	clientTabs->setObjectName(QStringLiteral("mcpClientTabs"));
	openCodeLocalEdit = MakeSnippetEditor(clientTabs);
	openCodeRemoteEdit = MakeSnippetEditor(clientTabs);
	claudeCodeEdit = MakeSnippetEditor(clientTabs);
	cursorEdit = MakeSnippetEditor(clientTabs);
	vsCodeEdit = MakeSnippetEditor(clientTabs);
	clientTabs->addTab(openCodeLocalEdit, QStringLiteral("OpenCode (Local)"));
	clientTabs->addTab(openCodeRemoteEdit, QStringLiteral("OpenCode (HTTP)"));
	clientTabs->addTab(claudeCodeEdit, QStringLiteral("Claude Code"));
	clientTabs->addTab(cursorEdit, QStringLiteral("Cursor"));
	clientTabs->addTab(vsCodeEdit, QStringLiteral("VS Code"));
	clientLayout->addWidget(clientTabs);

	copyConfigButton = new QPushButton(QStringLiteral("Copy Config"), clientGroup);
	copyConfigButton->setObjectName(QStringLiteral("mcpCopyConfigButton"));
	connect(copyConfigButton, &QPushButton::clicked, this, &OBSMcpSettingsDialog::OnCopyActiveConfigClicked);
	clientLayout->addWidget(copyConfigButton, 0, Qt::AlignRight);
	root->addWidget(clientGroup);

	auto *buttons = new QHBoxLayout();
	buttons->addStretch(1);
	applyButton = new QPushButton(QStringLiteral("Apply"), this);
	applyButton->setObjectName(QStringLiteral("mcpApplyButton"));
	applyButton->setDefault(true);
	connect(applyButton, &QPushButton::clicked, this, &OBSMcpSettingsDialog::OnApplyClicked);
	auto *closeButton = new QPushButton(QStringLiteral("Close"), this);
	connect(closeButton, &QPushButton::clicked, this, &QDialog::accept);
	buttons->addWidget(applyButton);
	buttons->addWidget(closeButton);
	root->addLayout(buttons);
}

void OBSMcpSettingsDialog::RefreshFromBackend()
{
	const QString raw = backend.statusJson ? backend.statusJson() : QStringLiteral("{}");
	const QJsonObject obj = QJsonDocument::fromJson(raw.toUtf8()).object();

	const bool ipcEnabled = obj.value(QStringLiteral("ipc_enabled")).toBool(true);
	const bool ipcRunning = obj.value(QStringLiteral("ipc_running")).toBool(false);
	const bool httpEnabled = obj.value(QStringLiteral("http_enabled")).toBool(false);
	const bool httpRunning = obj.value(QStringLiteral("http_running")).toBool(false);
	const int httpPort = obj.value(QStringLiteral("http_port")).toInt(kDefaultHttpPort);
	const QString ipcEndpoint = obj.value(QStringLiteral("ipc_endpoint")).toString();
	const QString httpUrl = obj.value(QStringLiteral("http_url")).toString();
	const QString httpToken = obj.value(QStringLiteral("http_token")).toString();

	if (ipcRunning && httpRunning) {
		statusLabel->setText(QStringLiteral("Running (Local IPC + Loopback HTTP)"));
	} else if (ipcRunning) {
		statusLabel->setText(QStringLiteral("Running (Local IPC)"));
	} else if (httpRunning) {
		statusLabel->setText(QStringLiteral("Running (Loopback HTTP)"));
	} else {
		statusLabel->setText(QStringLiteral("Stopped"));
	}

	ipcEnabledCheck->setChecked(ipcEnabled);
	ipcEndpointEdit->setText(ipcEndpoint);
	httpEnabledCheck->setChecked(httpEnabled);
	httpPortSpin->setValue(std::clamp(httpPort, kMinHttpPort, kMaxHttpPort));
	httpUrlEdit->setText(httpUrl);
	httpTokenEdit->setText(httpToken);

	UpdateControlStates();
	UpdateClientSnippets();
}

void OBSMcpSettingsDialog::UpdateControlStates()
{
	const bool httpOn = httpEnabledCheck->isChecked();
	httpPortSpin->setEnabled(httpOn);
	httpUrlEdit->setEnabled(httpOn);
	httpTokenEdit->setEnabled(httpOn);
	showTokenButton->setEnabled(httpOn);
	copyTokenButton->setEnabled(httpOn);
	regenerateTokenButton->setEnabled(httpOn);
}

void OBSMcpSettingsDialog::UpdateClientSnippets()
{
	const QString bridge = backend.resolveBridgeCommand
				       ? backend.resolveBridgeCommand()
				       : ResolveInstalledBridgeCommand(QCoreApplication::applicationDirPath());
	auto fetch = [&](const char *clientId) -> QString {
		if (!backend.clientConfigJson) {
			return QString();
		}
		return backend.clientConfigJson(QString::fromLatin1(clientId), bridge);
	};
	openCodeLocalEdit->setPlainText(fetch("opencode-local"));
	openCodeRemoteEdit->setPlainText(fetch("opencode-remote"));
	claudeCodeEdit->setPlainText(fetch("claude-code"));
	cursorEdit->setPlainText(fetch("cursor"));
	vsCodeEdit->setPlainText(fetch("vscode"));
}

QString OBSMcpSettingsDialog::StatusText() const
{
	return statusLabel ? statusLabel->text() : QString();
}

QString OBSMcpSettingsDialog::ActiveClientConfigText() const
{
	if (!clientTabs) {
		return QString();
	}
	if (auto *edit = qobject_cast<QPlainTextEdit *>(clientTabs->currentWidget())) {
		return edit->toPlainText();
	}
	return QString();
}

void OBSMcpSettingsDialog::OnApplyClicked()
{
	errorLabel->hide();
	if (!backend.applySettings) {
		return;
	}
	const uint16_t port = static_cast<uint16_t>(httpPortSpin->value());
	const QString error = backend.applySettings(ipcEnabledCheck->isChecked(), httpEnabledCheck->isChecked(), port);
	if (!error.isEmpty()) {
		errorLabel->setText(error);
		errorLabel->show();
	}
	RefreshFromBackend();
}

void OBSMcpSettingsDialog::OnRegenerateTokenClicked()
{
	errorLabel->hide();
	if (!backend.regenerateToken) {
		return;
	}
	const QString token = backend.regenerateToken();
	if (!token.isEmpty()) {
		httpTokenEdit->setText(token);
	}
	RefreshFromBackend();
}

void OBSMcpSettingsDialog::OnCopyEndpointClicked()
{
	CopyToClipboard(ipcEndpointEdit->text());
}

void OBSMcpSettingsDialog::OnCopyTokenClicked()
{
	CopyToClipboard(httpTokenEdit->text());
}

void OBSMcpSettingsDialog::OnToggleTokenVisibility(bool checked)
{
	httpTokenEdit->setEchoMode(checked ? QLineEdit::Normal : QLineEdit::Password);
	showTokenButton->setText(checked ? QStringLiteral("Hide") : QStringLiteral("Show"));
}

void OBSMcpSettingsDialog::OnCopyActiveConfigClicked()
{
	CopyToClipboard(ActiveClientConfigText());
}
