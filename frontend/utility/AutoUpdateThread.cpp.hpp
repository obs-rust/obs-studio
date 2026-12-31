#include "frontend/build/frontend-windows-autoupdatethread.pch.hpp"

/* OBS-Studio-Rust updates only from obs-rust releases (#1729, #1736): certified
 * ones on the default "stable" branch, or daily ones on the opt-in "nightly"
 * branch, whose signed manifest the daily run writes onto the continuous
 * pre-release (#1759, obs-rust-update.hpp's ObsRustFeedUrl).
 * release-rust.yaml's certify job attaches manifest.json (+ .sig, RSA-signed
 * with the key in data/OBSPublicRSAKey.pem) to the release it promotes to
 * "Latest"; releases/latest/download/ never resolves to a daily pre-release.
 * The manifest names each Windows ZIP with its SHA-256. The ZIP is verified
 * here and again by the installer step, which waits for OBS to exit, copies
 * the ZIP's tree over the install and restarts OBS. Upstream's per-file
 * installer in frontend/updater/ only speaks upstream's CDN. */

#ifndef WIN_UPDATE_FEED_URL
#define WIN_UPDATE_FEED_URL "https://github.com/obs-rust/obs-studio/releases/latest/download/"
#endif

#ifndef WIN_RELEASE_DOWNLOAD_URL
#define WIN_RELEASE_DOWNLOAD_URL "https://github.com/obs-rust/obs-studio/releases/download/"
#endif

#ifndef WIN_DEFAULT_BRANCH
#define WIN_DEFAULT_BRANCH "stable"
#endif

/* ------------------------------------------------------------------------ */

using namespace std;

struct ObsRustRelease {
	string version;
	string tag;
	string notes;
	string name;
	string url;
	string sha256;
	uint64_t size = 0;
};

static const char *CurrentObsRustVersion()
{
#ifdef OBS_RUST_VERSION
	return OBS_RUST_VERSION;
#else
	return "";
#endif
}

/* The ZIP for the architecture this obs64.exe was built for. */
static const char *WindowsArch()
{
	auto base = (const uint8_t *)GetModuleHandleW(nullptr);
	auto dos = (const IMAGE_DOS_HEADER *)base;
	auto nt = (const IMAGE_NT_HEADERS *)(base + dos->e_lfanew);
	return nt->FileHeader.Machine == IMAGE_FILE_MACHINE_ARM64 ? "arm64" : "x64";
}

static bool IsHexDigest(const string &s)
{
	if (s.size() != 64) {
		return false;
	}
	for (char c : s) {
		if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) {
			return false;
		}
	}
	return true;
}

static void ParseObsRustManifest(const string &text, ObsRustRelease &out)
{
	ObsRustUpdateInfo common;
	string parseError;
	if (!ParseObsRustManifestMetadata(text, common, parseError)) {
		throw parseError;
	}
	out.version = common.version;
	out.tag = common.tag;
	out.notes = common.notes;

	nlohmann::json manifest = nlohmann::json::parse(text);
	const nlohmann::json &zip = manifest.at("windows").at(WindowsArch());
	out.name = zip.at("name").get<string>();
	out.url = zip.at("url").get<string>();
	out.sha256 = zip.at("sha256").get<string>();
	out.size = zip.at("size").get<uint64_t>();

	string prefix = WIN_RELEASE_DOWNLOAD_URL + out.tag + "/";
	if (out.url.compare(0, prefix.size(), prefix) != 0 || out.name.find_first_of("/\\") != string::npos ||
	    out.url != prefix + out.name) {
		throw strprintf("Update manifest names an unexpected download: %s", out.url.c_str());
	}
	if (!IsHexDigest(out.sha256) || !out.size) {
		throw string("Update manifest has no valid SHA-256 or size");
	}
}

static string PowerShellQuote(const string &s)
{
	string out = "'";
	for (char c : s) {
		out += c;
		if (c == '\'') {
			out += c;
		}
	}
	return out + "'";
}

/* Whether this user can write to the install (else the installer runs elevated). */
static bool CanWriteTo(const wstring &dir)
{
	wstring probe = dir + L"\\.obs-studio-rust-update-probe";
	HANDLE file = CreateFileW(probe.c_str(), GENERIC_WRITE, 0, nullptr, CREATE_ALWAYS,
				  FILE_ATTRIBUTE_TEMPORARY | FILE_FLAG_DELETE_ON_CLOSE, nullptr);
	if (file == INVALID_HANDLE_VALUE) {
		return false;
	}
	CloseHandle(file);
	return true;
}

/* ------------------------------------------------------------------------ */

void AutoUpdateThread::info(const QString &title, const QString &text)
{
	InformOnUiThread(this, []() { return App()->GetMainWindow(); }, title, text, QTStr("OK"));
}

int AutoUpdateThread::queryUpdate(bool localManualUpdate, const char *text_utf8)
{
	const QString text = text_utf8;
	return AskOnUiThread(this, OBSUpdate::No, [=](const UiAnswer &answer) {
		OpenAsQuestion(new OBSUpdate(App()->GetMainWindow(), localManualUpdate, text), answer);
	});
}

bool AutoUpdateThread::queryRepair()
{
	return AskOnUiThread(this, QMessageBox::Cancel, [](const UiAnswer &answer) {
		       auto *box = new QMessageBox(QMessageBox::Question, QTStr("Updater.RepairConfirm.Title"),
						   QTStr("Updater.RepairConfirm.Text"), QMessageBox::NoButton,
						   App()->GetMainWindow());
		       box->addButton(QMessageBox::Yes)->setText(QTStr("Yes"));
		       box->addButton(QMessageBox::Cancel)->setText(QTStr("Cancel"));
		       OpenAsQuestion(box, answer);
	       }) == QMessageBox::Yes;
}

void AutoUpdateThread::run()
try {
	string text;
	bool updatesAvailable = false;

	struct FinishedTrigger {
		inline ~FinishedTrigger()
		{
			QMetaObject::invokeMethod(OBSBasic::Get(), &OBSBasic::updateCheckFinished);
		}
	} finishedTrigger;

	const string current = CurrentObsRustVersion();
	if (!ObsRustVersionIsValid(current)) {
		throw string("Not an OBS-Studio-Rust build; no update feed");
	}

	/* ----------------------------------- *
	 * get branches from server            */

	if (FetchAndVerifyFile("branches", "obs-studio\\updates\\branches.json", WIN_UPDATE_FEED_URL "branches.json",
			       &text)) {
		App()->SetBranchData(text);
	}

	/* Stable reads certified releases; nightly (opt-in, General > Updates)
	 * reads the daily feed on the continuous pre-release (#1759). Anything
	 * else (an upstream branch such as "beta") falls back to stable. */
	string branch = WIN_DEFAULT_BRANCH;
	const char *config_branch = config_get_string(App()->GetAppConfig(), "General", "UpdateBranch");
	if (config_branch && ObsRustUpdateBranchIsKnown(config_branch)) {
		branch = config_branch;
	} else if (config_branch) {
		config_set_string(App()->GetAppConfig(), "General", "UpdateBranch", WIN_DEFAULT_BRANCH);
	}

	auto channelDisplayLabel = [&branch]() -> QString {
		const char *key = branch == OBS_RUST_NIGHTLY_BRANCH ? "Basic.Settings.General.ChannelName.nightly"
								    : "Basic.Settings.General.ChannelName.stable";
		QString label = QTStr(key);
		if (label.startsWith("Basic.Settings.")) {
			return branch == OBS_RUST_NIGHTLY_BRANCH ? QStringLiteral("Nightly") : QStringLiteral("Stable");
		}
		return label;
	};

	/* ----------------------------------- *
	 * get the latest release of the branch */

	text.clear();
	const string manifestUrl = ObsRustFeedUrl(WIN_UPDATE_FEED_URL "manifest.json", branch);
	const string manifestCache = branch == WIN_DEFAULT_BRANCH ? "obs-studio\\updates\\manifest.json"
								  : "obs-studio\\updates\\manifest-" + branch + ".json";
	if (!FetchAndVerifyFile("manifest", manifestCache.c_str(), manifestUrl.c_str(), &text)) {
		if (manualUpdate) {
			info(QTStr("Updater.NoUpdatesAvailable.Title"),
			     QTStr("Updater.NoUpdatesAvailable.Details")
				     .arg(QString::fromStdString(current), channelDisplayLabel()));
		}
		return;
	}

	ObsRustRelease release;
	try {
		ParseObsRustManifest(text, release);
	} catch (const nlohmann::json::exception &e) {
		throw strprintf("Failed to parse manifest: %s", e.what());
	}

	int order = CompareObsRustVersions(release.version, current);
	updatesAvailable = order > 0;
	blog(LOG_INFO, "Update check: running %s, latest %s release %s", current.c_str(), branch.c_str(),
	     release.version.c_str());

	if (!updatesAvailable && !repairMode) {
		if (!manualUpdate) {
			config_set_int(App()->GetAppConfig(), "General", "LastUpdateCheck", (long long)time(nullptr));
		}
		if (OBSBasic *main = OBSBasic::Get()) {
			QMetaObject::invokeMethod(main, &OBSBasic::ClearAvailableUpdate, Qt::QueuedConnection);
		}
		if (manualUpdate) {
			info(QTStr("Updater.NoUpdatesAvailable.Title"),
			     QTStr("Updater.NoUpdatesAvailable.Details")
				     .arg(QString::fromStdString(current), channelDisplayLabel()));
		}
		return;
	} else if (updatesAvailable && repairMode) {
		info(QTStr("Updater.RepairButUpdatesAvailable.Title"), QTStr("Updater.RepairButUpdatesAvailable.Text"));
		return;
	} else if (repairMode && order != 0) {
		/* Never "repair" to an older release. */
		info(QTStr("Updater.NoUpdatesAvailable.Title"), QTStr("Updater.NoUpdatesAvailable.Text"));
		return;
	}

	/* ----------------------------------- *
	 * skip this version if set to skip    */

	const char *skipUpdateVer = config_get_string(App()->GetAppConfig(), "General", "SkipUpdateVersion");
	const string skipStr = skipUpdateVer ? skipUpdateVer : "";
	if (!repairMode &&
	    DecideObsRustUpdate(current, release.version, skipStr, manualUpdate) == ObsRustUpdateDecision::Skipped) {
		if (OBSBasic *main = OBSBasic::Get()) {
			QMetaObject::invokeMethod(main, &OBSBasic::ClearAvailableUpdate, Qt::QueuedConnection);
		}
		return;
	}

	/* ----------------------------------- *
	 * query user for update               */

	if (repairMode) {
		if (!queryRepair()) {
			return;
		}
	} else {
		ObsRustUpdateInfo updateInfo;
		updateInfo.version = release.version;
		updateInfo.tag = release.tag;
		updateInfo.channel = branch;
		updateInfo.notes = release.notes;
		updateInfo.releaseUrl = ObsRustReleasePageUrl(release.tag);
		const string notesHtml = FormatObsRustUpdateNotesHtml(updateInfo, current, false);

		if (OBSBasic *main = OBSBasic::Get()) {
			QMetaObject::invokeMethod(main, &OBSBasic::NotifyUpdateAvailable, Qt::QueuedConnection,
						  QString::fromStdString(release.version),
						  QString::fromStdString(current), QString::fromStdString(branch),
						  QString::fromStdString(release.tag),
						  QString::fromStdString(updateInfo.releaseUrl),
						  QString::fromStdString(notesHtml), false);
		}

		int queryResult = queryUpdate(manualUpdate, notesHtml.c_str());

		if (isInterruptionRequested()) {
			/* OBS closes and the user did not answer: ask again next time. */
			return;
		}

		if (queryResult == OBSUpdate::No) {
			if (!manualUpdate) {
				long long t = (long long)time(nullptr);
				config_set_int(App()->GetAppConfig(), "General", "LastUpdateCheck", t);
			}
			return;

		} else if (queryResult == OBSUpdate::Skip) {
			config_set_string(App()->GetAppConfig(), "General", "SkipUpdateVersion",
					  release.version.c_str());
			if (OBSBasic *main = OBSBasic::Get()) {
				QMetaObject::invokeMethod(main, &OBSBasic::ClearAvailableUpdate, Qt::QueuedConnection);
			}
			return;
		}
	}

	/* ----------------------------------- *
	 * download and verify the release ZIP */

	string zip;
	string error;
	string unusedSignature; /* follows the release asset's redirect */
	long responseCode = 0;
	if (!GetRemoteFile(release.url.c_str(), zip, error, &responseCode, nullptr, "", nullptr, {},
			   &unusedSignature) ||
	    responseCode != 200) {
		if (isInterruptionRequested()) {
			throw string("OBS closed during the update download; nothing was installed");
		}
		info(QTStr("Updater.FailedToLaunch"), QString::fromStdString(release.url));
		throw strprintf("Failed to download %s: %s", release.url.c_str(), error.c_str());
	}

	QByteArray digest =
		QCryptographicHash::hash(QByteArrayView(zip.data(), (qsizetype)zip.size()), QCryptographicHash::Sha256)
			.toHex();
	if (zip.size() != release.size || digest.toStdString() != release.sha256) {
		info(QTStr("Updater.FailedToLaunch"), QTStr("Updater.FailedToLaunch"));
		throw strprintf("%s does not match the signed manifest", release.name.c_str());
	}

	BPtr<char> zipPath = GetAppConfigPathPtr("obs-studio\\updates\\obs-studio-rust-update.zip");
	QFile zipFile(QString::fromUtf8(zipPath.Get()));
	if (!zipFile.open(QIODevice::WriteOnly | QIODevice::Truncate) ||
	    zipFile.write(zip.data(), (qint64)zip.size()) != (qint64)zip.size() || !zipFile.flush()) {
		throw strprintf("Could not write '%s'", zipPath.Get());
	}
	zipFile.close();
	zip.clear();
	zip.shrink_to_fit();

	/* ----------------------------------- *
	 * install directory and restart       */

	wchar_t exePath[MAX_PATH];
	GetModuleFileNameW(nullptr, exePath, _countof(exePath) - 1);
	exePath[_countof(exePath) - 1] = 0;
	wstring baseDir = exePath;
	for (int i = 0; i < 3; i++) { /* <install>\\bin\\64bit\\obs64.exe */
		size_t slash = baseDir.find_last_of(L'\\');
		if (slash == wstring::npos) {
			throw string("Could not find the install directory");
		}
		baseDir.resize(slash);
	}

	string restartArgs;
	obs_cmdline_args obs_args = obs_get_cmdline_args();
	for (int idx = 1; idx < obs_args.argc; idx++) {
		restartArgs += (restartArgs.empty() ? "" : " ") + string(obs_args.argv[idx]);
	}
	/* Portable mode can be enabled via sentinel files, so copying the
	 * command line doesn't guarantee the flag to be there. */
	if (App()->IsPortableMode() && restartArgs.find("--portable") == string::npos) {
		restartArgs += restartArgs.empty() ? "--portable" : " --portable";
	}

	/* ----------------------------------- *
	 * run the installer step              */

	string script =
		"$ErrorActionPreference = 'Stop'\n"
		"$zip = " +
		PowerShellQuote(zipPath.Get()) +
		"\n"
		"$dest = " +
		PowerShellQuote(QString::fromStdWString(baseDir).toStdString()) +
		"\n"
		"$exe = " +
		PowerShellQuote(QString::fromWCharArray(exePath).toStdString()) +
		"\n"
		"$restartArgs = " +
		PowerShellQuote(restartArgs) +
		"\n"
		"$sha = " +
		PowerShellQuote(release.sha256) +
		"\n"
		"$obsPid = " +
		to_string(GetCurrentProcessId()) +
		"\n"
		"try { Wait-Process -Id $obsPid -Timeout 120 -ErrorAction SilentlyContinue } catch {}\n"
		"try {\n"
		"  if ((Get-FileHash -Algorithm SHA256 -LiteralPath $zip).Hash -ne $sha) {\n"
		"    throw 'The downloaded update does not match its signed manifest.' }\n"
		"  $tmp = Join-Path ([IO.Path]::GetTempPath()) ('obs-studio-rust-update-' + [guid]::NewGuid())\n"
		"  Expand-Archive -LiteralPath $zip -DestinationPath $tmp\n"
		"  if (-not (Test-Path -LiteralPath (Join-Path $tmp 'bin\\64bit\\obs64.exe'))) {\n"
		"    throw 'The update has no bin\\64bit\\obs64.exe.' }\n"
		"  robocopy $tmp $dest /E /R:5 /W:2 /NFL /NDL /NJH /NJS | Out-Null\n"
		"  if ($LASTEXITCODE -ge 8) { throw \"Copying the update failed (robocopy $LASTEXITCODE).\" }\n"
		"  Remove-Item -LiteralPath $tmp -Recurse -Force\n"
		"  Remove-Item -LiteralPath $zip -Force\n"
		"} catch {\n"
		"  Add-Type -AssemblyName PresentationFramework\n"
		"  [System.Windows.MessageBox]::Show(\"OBS-Studio-Rust update failed: $_\", 'OBS-Studio-Rust') | Out-Null\n"
		"}\n"
		"$start = @{ FilePath = $exe; WorkingDirectory = (Split-Path -LiteralPath $exe) }\n"
		"if ($restartArgs) { $start.ArgumentList = $restartArgs }\n"
		"Start-Process @start\n";

	QString scriptText = QString::fromStdString(script);
	QByteArray utf16((const char *)scriptText.utf16(), (qsizetype)scriptText.size() * 2);
	QString encoded = QString::fromLatin1(utf16.toBase64());
	wstring parameters =
		L"-NoProfile -NonInteractive -ExecutionPolicy Bypass -WindowStyle Hidden -EncodedCommand " +
		encoded.toStdWString();

	SHELLEXECUTEINFOW execInfo = {};
	execInfo.cbSize = sizeof(execInfo);
	execInfo.lpVerb = CanWriteTo(baseDir) ? nullptr : L"runas";
	execInfo.lpFile = L"powershell.exe";
	execInfo.lpParameters = parameters.c_str();
	execInfo.nShow = SW_HIDE;

	if (isInterruptionRequested()) {
		throw string("OBS closed before the update was installed");
	}

	if (!ShellExecuteExW(&execInfo)) {
		QString msg = QTStr("Updater.FailedToLaunch");
		info(msg, msg);
		throw strprintf("Can't launch the update installer: %lu", GetLastError());
	}

	/* force OBS to perform another update check immediately after updating
	 * in case of issues with the new version */
	config_set_int(App()->GetAppConfig(), "General", "LastUpdateCheck", 0);
	config_set_string(App()->GetAppConfig(), "General", "SkipUpdateVersion", "0");

	QMetaObject::invokeMethod(OBSBasic::Get(), &OBSBasic::close);

} catch (string &text) {
	blog(LOG_WARNING, "%s: %s", __FUNCTION__, text.c_str());
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef WIN_UPDATE_FEED_URL
#undef WIN_RELEASE_DOWNLOAD_URL
#undef WIN_DEFAULT_BRANCH
