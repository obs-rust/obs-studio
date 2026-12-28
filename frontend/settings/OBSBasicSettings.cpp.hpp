/******************************************************************************
 Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>
 Philippe Groarke <philippe.groarke@gmail.com>
 
 This program is free software: you can redistribute it and/or modify
 it under the terms of the GNU General Public License as published by
 the Free Software Foundation, either version 2 of the License, or
 (at your option) any later version.
 
 This program is distributed in the hope that it will be useful,
 but WITHOUT ANY WARRANTY; without even the implied warranty of
 MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
 GNU General Public License for more details.
 
 You should have received a copy of the GNU General Public License
 along with this program.  If not, see <http://www.gnu.org/licenses/>.
 ******************************************************************************/

#include "frontend/build/frontend-settings.pch.hpp"

using namespace std;

extern const char *get_simple_output_encoder(const char *encoder);

extern bool restart;
extern bool opt_allow_opengl;
extern bool cef_js_avail;

static inline bool ResTooHigh(uint32_t cx, uint32_t cy)
{
	return cx > 16384 || cy > 16384;
}

static inline bool ResTooLow(uint32_t cx, uint32_t cy)
{
	return cx < 32 || cy < 32;
}

/* parses "[width]x[height]", string, i.e. 1024x768 */
static bool ConvertResText(const char *res, uint32_t &cx, uint32_t &cy)
{
	BaseLexer lex;
	base_token token;

	lexer_start(lex, res);

	/* parse width */
	if (!lexer_getbasetoken(lex, &token, IGNORE_WHITESPACE)) {
		return false;
	}
	if (token.type != BASETOKEN_DIGIT) {
		return false;
	}

	cx = static_cast<uint32_t>(std::stoul(token.text.array));

	/* parse 'x' */
	if (!lexer_getbasetoken(lex, &token, IGNORE_WHITESPACE)) {
		return false;
	}
	if (strref_cmpi(&token.text, "x") != 0) {
		return false;
	}

	/* parse height */
	if (!lexer_getbasetoken(lex, &token, IGNORE_WHITESPACE)) {
		return false;
	}
	if (token.type != BASETOKEN_DIGIT) {
		return false;
	}

	cy = static_cast<uint32_t>(std::stoul(token.text.array));

	/* shouldn't be any more tokens after this */
	if (lexer_getbasetoken(lex, &token, IGNORE_WHITESPACE)) {
		return false;
	}

	if (ResTooHigh(cx, cy) || ResTooLow(cx, cy)) {
		cx = cy = 0;
		return false;
	}

	return true;
}

static inline bool WidgetChanged(QWidget *widget)
{
	return widget->property("changed").toBool();
}

static inline void SetComboByName(QComboBox *combo, const QString &name)
{
	int idx = combo->findText(name);
	if (idx != -1) {
		combo->setCurrentIndex(idx);
	}
}

static inline bool SetComboByValue(QComboBox *combo, const QString &name)
{
	int idx = combo->findData(name);
	if (idx != -1) {
		combo->setCurrentIndex(idx);
		return true;
	}

	return false;
}

static inline bool SetInvalidValue(QComboBox *combo, const QString &name, const QVariant &data)
{
	combo->insertItem(0, name, data);

	QStandardItemModel *model = dynamic_cast<QStandardItemModel *>(combo->model());
	if (!model) {
		return false;
	}

	QStandardItem *item = model->item(0);
	item->setFlags(Qt::NoItemFlags);

	combo->setCurrentIndex(0);
	return true;
}

static inline QString GetComboData(QComboBox *combo)
{
	int idx = combo->currentIndex();
	if (idx == -1) {
		return QString();
	}

	return combo->itemData(idx).toString();
}

static int FindEncoder(QComboBox *combo, const char *name, int id)
{
	FFmpegCodec codec{name, id};

	for (int i = 0; i < combo->count(); i++) {
		QVariant v = combo->itemData(i);
		if (!v.isNull()) {
			if (codec == v.value<FFmpegCodec>()) {
				return i;
			}
		}
	}
	return -1;
}

#define INVALID_BITRATE 10000
static int FindClosestAvailableAudioBitrate(QComboBox *box, int bitrate)
{
	QList<int> bitrates;
	int prev = 0;
	int next = INVALID_BITRATE;

	for (int i = 0; i < box->count(); i++) {
		bitrates << box->itemText(i).toInt();
	}

	for (int val : bitrates) {
		if (next > val) {
			if (val == bitrate) {
				return bitrate;
			}

			if (val < next && val > bitrate) {
				next = val;
			}
			if (val > prev && val < bitrate) {
				prev = val;
			}
		}
	}

	if (next != INVALID_BITRATE) {
		return next;
	}
	if (prev != 0) {
		return prev;
	}
	return 192;
}
#undef INVALID_BITRATE

static void PopulateSimpleBitrates(QComboBox *box, bool opus)
{
	auto &bitrateMap = opus ? GetSimpleOpusEncoderBitrateMap() : GetSimpleAACEncoderBitrateMap();
	if (bitrateMap.empty()) {
		return;
	}

	vector<pair<QString, QString>> pairs;
	for (auto &entry : bitrateMap) {
		pairs.emplace_back(QString::number(entry.first), obs_encoder_get_display_name(entry.second.c_str()));
	}

	QString currentBitrate = box->currentText();
	box->clear();

	for (auto &pair : pairs) {
		box->addItem(pair.first);
		box->setItemData(box->count() - 1, pair.second, Qt::ToolTipRole);
	}

	if (box->findData(currentBitrate) == -1) {
		int bitrate = FindClosestAvailableAudioBitrate(box, currentBitrate.toInt());
		box->setCurrentText(QString::number(bitrate));
	} else {
		box->setCurrentText(currentBitrate);
	}
}

static void PopulateAdvancedBitrates(initializer_list<QComboBox *> boxes, const char *stream_id, const char *rec_id)
{
	auto &streamBitrates = GetAudioEncoderBitrates(stream_id);
	auto &recBitrates = GetAudioEncoderBitrates(rec_id);
	if (streamBitrates.empty() || recBitrates.empty()) {
		return;
	}

	QList<int> streamBitratesList;
	for (auto &bitrate : streamBitrates) {
		streamBitratesList << bitrate;
	}

	for (auto box : boxes) {
		QString currentBitrate = box->currentText();
		box->clear();

		for (auto &bitrate : recBitrates) {
			if (streamBitratesList.indexOf(bitrate) == -1) {
				continue;
			}

			box->addItem(QString::number(bitrate));
		}

		if (box->findData(currentBitrate) == -1) {
			int bitrate = FindClosestAvailableAudioBitrate(box, currentBitrate.toInt());
			box->setCurrentText(QString::number(bitrate));
		} else {
			box->setCurrentText(currentBitrate);
		}
	}
}

static std::tuple<uint32_t, uint32_t> aspect_ratio(uint32_t cx, uint32_t cy)
{
	uint32_t common = std::gcd(cx, cy);
	uint32_t newCX = cx / common;
	uint32_t newCY = cy / common;

	if (newCX == 8 && newCY == 5) {
		newCX = 16;
		newCY = 10;
	}

	return std::make_tuple(newCX, newCY);
}

static inline void HighlightGroupBoxLabel(QGroupBox *gb, QWidget *widget, QString objectName)
{
	QFormLayout *layout = qobject_cast<QFormLayout *>(gb->layout());

	if (!layout) {
		return;
	}

	QLabel *label = qobject_cast<QLabel *>(layout->labelForField(widget));

	if (label) {
		label->setObjectName(objectName);

		label->style()->unpolish(label);
		label->style()->polish(label);
	}
}

void RestrictResetBitrates(initializer_list<QComboBox *> boxes, int maxbitrate);

/* clang-format off */
#define COMBO_CHANGED   &QComboBox::currentIndexChanged
#define EDIT_CHANGED    &QLineEdit::textChanged
#define CBEDIT_CHANGED  &QComboBox::editTextChanged
#define CHECK_CHANGED   &QCheckBox::toggled
#define GROUP_CHANGED   &QGroupBox::toggled
#define SCROLL_CHANGED  &QSpinBox::valueChanged
#define DSCROLL_CHANGED &QDoubleSpinBox::valueChanged
#define TEXT_CHANGED    &QPlainTextEdit::textChanged
#define SLIDER_CHANGED  &QSlider::valueChanged

#define GENERAL_CHANGED &OBSBasicSettings::GeneralChanged
#define STREAM1_CHANGED &OBSBasicSettings::Stream1Changed
#define OUTPUTS_CHANGED &OBSBasicSettings::OutputsChanged
#define AUDIO_RESTART   &OBSBasicSettings::AudioChangedRestart
#define AUDIO_CHANGED   &OBSBasicSettings::AudioChanged
#define VIDEO_RES       &OBSBasicSettings::VideoChangedResolution
#define VIDEO_CHANGED   &OBSBasicSettings::VideoChanged
#define A11Y_CHANGED    &OBSBasicSettings::A11yChanged
#define APPEAR_CHANGED  &OBSBasicSettings::AppearanceChanged
#define ADV_CHANGED     &OBSBasicSettings::AdvancedChanged
#define ADV_RESTART     &OBSBasicSettings::AdvancedChangedRestart
/* clang-format on */

namespace {
/* The "Rescale Output" filter and resolution boxes of one Output tab, driven
 * through utility/output-rescale.h. */
struct RescaleBoxes {
	QComboBox *filter;
	QComboBox *res;
};

output_rescale_ops RescaleOps(RescaleBoxes *boxes)
{
	output_rescale_ops ops = {};
	ops.param = boxes;
	ops.rescales = [](void *param) {
		auto *b = static_cast<RescaleBoxes *>(param);
		return b->filter->currentData() != OBS_SCALE_DISABLE;
	};
	ops.filter_enabled = [](void *param) {
		/* The box's own state, not whether a parent is disabled. */
		return !static_cast<RescaleBoxes *>(param)->filter->testAttribute(Qt::WA_ForceDisabled);
	};
	ops.set_filter_enabled = [](void *param, bool enabled) {
		static_cast<RescaleBoxes *>(param)->filter->setEnabled(enabled);
	};
	ops.set_res_enabled = [](void *param, bool enabled) {
		static_cast<RescaleBoxes *>(param)->res->setEnabled(enabled);
	};
	return ops;
}
} // namespace

OBSBasicSettings::OBSBasicSettings(QWidget *parent)
	: QDialog(parent),
	  main(qobject_cast<OBSBasic *>(parent)),
	  ui(new Ui::OBSBasicSettings)
{
	string path;

	EnableThreadedMessageBoxes(true);

	setWindowFlags(windowFlags() & ~Qt::WindowContextHelpButtonHint);

	ui->setupUi(this);

	main->EnableOutputs(false);

	ui->listWidget->setAttribute(Qt::WA_MacShowFocusRect, false);

	/* clang-format off */
	HookWidget(ui->language,             COMBO_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->updateChannelBox,     COMBO_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->enableAutoUpdates,    CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->openStatsOnStartup,   CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->hideOBSFromCapture,   CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->warnBeforeStreamStart,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->warnBeforeStreamStop, CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->warnBeforeRecordStop, CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->hideProjectorCursor,  CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->projectorAlwaysOnTop, CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->recordWhenStreaming,  CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->keepRecordStreamStops,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->replayWhileStreaming, CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->keepReplayStreamStops,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->systemTrayEnabled,    CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->systemTrayWhenStarted,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->systemTrayAlways,     CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->saveProjectors,       CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->closeProjectors,      CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->snappingEnabled,      CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->screenSnapping,       CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->centerSnapping,       CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->sourceSnapping,       CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->snapDistance,         DSCROLL_CHANGED,GENERAL_CHANGED);
	HookWidget(ui->overflowHide,         CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->overflowAlwaysVisible,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->overflowSelectionHide,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->previewSafeAreas,     CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->automaticSearch,      CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->previewSpacingHelpers,CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->doubleClickSwitch,    CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->studioPortraitLayout, CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->prevProgLabelToggle,  CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->multiviewMouseSwitch, CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->multiviewDrawNames,   CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->multiviewDrawAreas,   CHECK_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->multiviewLayout,      COMBO_CHANGED,  GENERAL_CHANGED);
	HookWidget(ui->theme, 		     COMBO_CHANGED,  APPEAR_CHANGED);
	HookWidget(ui->themeVariant,	     COMBO_CHANGED,  APPEAR_CHANGED);
	HookWidget(ui->appearanceFontScale,  SLIDER_CHANGED, APPEAR_CHANGED);
	HookWidget(ui->appearanceDensity1,   CHECK_CHANGED,  APPEAR_CHANGED);
	HookWidget(ui->appearanceDensity2,   CHECK_CHANGED,  APPEAR_CHANGED);
	HookWidget(ui->appearanceDensity3,   CHECK_CHANGED,  APPEAR_CHANGED);
	HookWidget(ui->appearanceDensity4,   CHECK_CHANGED,  APPEAR_CHANGED);
	HookWidget(ui->baseResolution,       CBEDIT_CHANGED, VIDEO_RES);
	HookWidget(ui->outputResolution,     CBEDIT_CHANGED, VIDEO_RES);
	HookWidget(ui->downscaleFilter,      COMBO_CHANGED,  VIDEO_CHANGED);
	HookWidget(ui->fpsType,              COMBO_CHANGED,  VIDEO_CHANGED);
	HookWidget(ui->fpsCommon,            COMBO_CHANGED,  VIDEO_CHANGED);
	HookWidget(ui->fpsInteger,           SCROLL_CHANGED, VIDEO_CHANGED);
	HookWidget(ui->fpsNumerator,         SCROLL_CHANGED, VIDEO_CHANGED);
	HookWidget(ui->fpsDenominator,       SCROLL_CHANGED, VIDEO_CHANGED);
	HookWidget(ui->colorsGroupBox,       GROUP_CHANGED,  A11Y_CHANGED);
	HookWidget(ui->colorPreset,          COMBO_CHANGED,  A11Y_CHANGED);
	/* clang-format on */

#ifndef OBS_PLATFORM_HAS_UPDATE_BRANCHES
	delete ui->updateSettingsGroupBox;
	ui->updateSettingsGroupBox = nullptr;
	ui->updateChannelLabel = nullptr;
	ui->updateChannelBox = nullptr;
	ui->enableAutoUpdates = nullptr;
	ui->checkForUpdatesButton = nullptr;
#else
	// Hide update section if disabled
	if (App()->IsUpdaterDisabled()) {
		ui->updateSettingsGroupBox->hide();
	}
	connect(ui->checkForUpdatesButton, &QPushButton::clicked, this, [this]() {
		if (ui->updateChannelBox && WidgetChanged(ui->updateChannelBox)) {
			int branchIdx = ui->updateChannelBox->currentIndex();
			QString branchName = ui->updateChannelBox->itemData(branchIdx).toString();
			config_set_string(App()->GetAppConfig(), "General", "UpdateBranch", QT_TO_UTF8(branchName));
			config_save_safe(App()->GetAppConfig(), "tmp", nullptr);
		}
		main->CheckForUpdates(true);
	});
#endif

#ifdef OBS_SETTINGS_WINDOWS
	if (!SetDisplayAffinitySupported()) {
		delete ui->hideOBSFromCapture;
		ui->hideOBSFromCapture = nullptr;
	}
#else
	delete ui->hideOBSFromCapture;
	ui->hideOBSFromCapture = nullptr;
#endif

	//Apply button disabled until change.
	EnableApplyButton(false);

	installEventFilter(new SettingsEventFilter());

	auto ReloadAudioSources = [](void *handler_data, calldata_t *param) {
		auto settings = static_cast<OBSBasicSettings *>(handler_data);
		auto source = static_cast<obs_source_t *>(calldata_ptr(param, "source"));

		if (!source) {
			return;
		}

		if (!(obs_source_get_output_flags(source) & OBS_SOURCE_AUDIO)) {
			return;
		}

		QMetaObject::invokeMethod(settings, &OBSBasicSettings::ReloadAudioSources, Qt::QueuedConnection);
	};
	sourceCreated.Connect(obs_get_signal_handler(), "source_create", ReloadAudioSources, this);
	channelChanged.Connect(obs_get_signal_handler(), "channel_change", ReloadAudioSources, this);

	hotkeyConflictIcon = QIcon::fromTheme("obs", QIcon(":/res/images/warning.svg"));

	auto ReloadHotkeys = [](void *handler_data, calldata_t *) {
		auto settings = static_cast<OBSBasicSettings *>(handler_data);
		QMetaObject::invokeMethod(settings, &OBSBasicSettings::ReloadHotkeys, OBS_INVALID_HOTKEY_ID);
	};
	hotkeyRegistered.Connect(obs_get_signal_handler(), "hotkey_register", ReloadHotkeys, this);

	auto ReloadHotkeysIgnore = [](void *handler_data, calldata_t *param) {
		auto settings = static_cast<OBSBasicSettings *>(handler_data);
		auto key = static_cast<obs_hotkey_t *>(calldata_ptr(param, "key"));
		QMetaObject::invokeMethod(settings, &OBSBasicSettings::ReloadHotkeys, obs_hotkey_get_id(key));
	};
	hotkeyUnregistered.Connect(obs_get_signal_handler(), "hotkey_unregister", ReloadHotkeysIgnore, this);

	ui->snappingEnabled->setAccessibleName(QTStr("Basic.Settings.General.Snapping"));
	ui->systemTrayEnabled->setAccessibleName(QTStr("Basic.Settings.General.SysTray"));

	App()->DisableHotkeys();

	QRegularExpression rx("\\d{1,5}x\\d{1,5}");
	QValidator *validator = new QRegularExpressionValidator(rx, this);
	ui->baseResolution->lineEdit()->setValidator(validator);
	ui->outputResolution->lineEdit()->setValidator(validator);

	/* Lazily initialize only the initially visible General tab on open;
	 * non-General tabs hydrate on first visit or on-demand cross-tab access. */
	SettingsTabPolicy::OpenInitialTabs(loading, [this](int page) { EnsurePageInitialized(page); });
	UpdateAutomaticReplayBufferCheckboxes();
	ClearChanged();
}

/* Builds the widgets of the Stream page, on the page's first use (#7797).
 * streamUi is null until then, like outputUi. */
void OBSBasicSettings::BuildStreamPage()
{
	streamUi = std::make_unique<Ui::OBSBasicSettingsStream>();

	/* Without a parent first, as in BuildAudioPage(). */
	auto *content = new QWidget;
	streamUi->setupUi(content);
	auto *layout = new QVBoxLayout(ui->streamPage);
	layout->setContentsMargins(0, 0, 0, 0);
	layout->addWidget(content);

	/* Before the tab order: with these flags the label takes the focus. */
	streamUi->multitrackVideoLadderStatus->setOpenExternalLinks(true);
	streamUi->multitrackVideoLadderStatus->setTextInteractionFlags(Qt::TextBrowserInteraction);
	RestoreTabOrder(ui->streamPage, ui->themeVariant);

	/* streamUi->service marks Stream changes in ServiceSelected. */
	streamUi->service->setProperty("changed", QVariant(false));
	/* clang-format off */
	HookWidget(streamUi->server,               COMBO_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->customServer,         EDIT_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->serviceCustomServer,  EDIT_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->key,                  EDIT_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->bandwidthTestEnable,  CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->twitchAddonDropdown,  COMBO_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->useAuth,              CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->authUsername,         EDIT_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->authPw,               EDIT_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->ignoreRecommended,    CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->whipSimulcastTotalLayers, SCROLL_CHANGED, STREAM1_CHANGED);
	HookWidget(streamUi->enableMultitrackVideo,      CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoMaximumAggregateBitrateAuto, CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoMaximumAggregateBitrate,     SCROLL_CHANGED, STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoMaximumVideoTracksAuto, CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoMaximumVideoTracks,     SCROLL_CHANGED, STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoStreamDumpEnable,            CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoConfigOverrideEnable,        CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoConfigOverride,              TEXT_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoAdditionalCanvas,            COMBO_CHANGED,   STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoDisableBFrames,              CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoDisableLookahead,            CHECK_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoPreset,                      COMBO_CHANGED,  STREAM1_CHANGED);
	HookWidget(streamUi->multitrackVideoTune,                        COMBO_CHANGED,  STREAM1_CHANGED);
	/* clang-format on */

	connect(streamUi->service, &QComboBox::currentIndexChanged, this, &OBSBasicSettings::ServiceSelected);
	connect(streamUi->server, &QComboBox::currentIndexChanged, this, &OBSBasicSettings::ServerSelected);
	connect(streamUi->customServer, &QLineEdit::textChanged, this, &OBSBasicSettings::CustomServerChanged);
	connect(streamUi->show, &QPushButton::clicked, this, &OBSBasicSettings::ShowKeyClicked);
	connect(streamUi->authPwShow, &QPushButton::clicked, this, &OBSBasicSettings::AuthPwShowClicked);
	connect(streamUi->connectAccount, &QPushButton::clicked, this, &OBSBasicSettings::ConnectAccountClicked);
	connect(streamUi->disconnectAccount, &QPushButton::clicked, this, &OBSBasicSettings::DisconnectAccountClicked);
	connect(streamUi->useStreamKey, &QPushButton::clicked, this, &OBSBasicSettings::UseStreamKeyClicked);
	connect(streamUi->useAuth, &QCheckBox::toggled, this, &OBSBasicSettings::UseAuthToggled);
	connect(streamUi->ignoreRecommended, &QCheckBox::toggled, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(streamUi->useStreamKeyAdv, &QCheckBox::clicked, this, &OBSBasicSettings::UseStreamKeyAdvClicked);
}

/* Builds the widgets of the Output page, on the page's first use: they took
 * half of the time it took to open Settings (#7797). outputUi is null until
 * then, so code outside the page has to check tabInitState or call
 * EnsurePageInitialized(Pages::OUTPUT) first. */
void OBSBasicSettings::BuildOutputPage()
{
	outputUi = std::make_unique<Ui::OBSBasicSettingsOutput>();
	outputUi->setupUi(ui->outputPage);

	/* Between the Stream page, or the Appearance page without it, and the rest. */
	QWidget *previous = ui->themeVariant;
	for (QWidget *widget = previous->nextInFocusChain(); widget != ui->themeVariant;
	     widget = widget->nextInFocusChain()) {
		if (widget->focusPolicy() != Qt::NoFocus && ui->streamPage->isAncestorOf(widget)) {
			previous = widget;
		}
	}
	RestoreTabOrder(ui->outputPage, previous);

	connect(outputUi->simpleOutputBrowse, &QPushButton::clicked, this,
		&OBSBasicSettings::SimpleOutputBrowseClicked);
	connect(outputUi->advOutRecPathBrowse, &QPushButton::clicked, this,
		&OBSBasicSettings::AdvOutRecPathBrowseClicked);
	connect(outputUi->advOutFFPathBrowse, &QPushButton::clicked, this,
		&OBSBasicSettings::AdvOutFFPathBrowseClicked);
	connect(outputUi->advOutEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutEncoderChanged);
	connect(outputUi->advOutRecEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutRecEncoderChanged);
	connect(outputUi->advOutFFIgnoreCompat, &QCheckBox::checkStateChanged, this,
		&OBSBasicSettings::AdvOutFFIgnoreCompatChanged);
	connect(outputUi->advOutFFFormat, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutFFFormatChanged);
	connect(outputUi->advOutFFAEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutFFAEncoderChanged);
	connect(outputUi->advOutFFVEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutFFVEncoderChanged);
	connect(outputUi->advOutFFType, &QComboBox::currentIndexChanged, this, &OBSBasicSettings::AdvOutFFTypeChanged);

	/* clang-format off */
	HookWidget(outputUi->outputMode,           COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutputPath,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleNoSpace,        CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecFormat,   COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutputVBitrate, SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutStrEncoder,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutStrAEncoder, COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutputABitrate, COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutAdvanced,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleStreamLowLatency, CHECK_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutPreset,      COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutCustom,      EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecQuality,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecEncoder,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecAEncoder, COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecTrack1,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecTrack2,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecTrack3,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecTrack4,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecTrack5,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutRecTrack6,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleOutMuxCustom,   EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleReplayBuf,      GROUP_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleRBSecMax,       SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->simpleRBMegsMax,      SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutEncoder,        COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutAEncoder,       COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRescale,        CBEDIT_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRescaleFilter,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack1,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack2,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack3,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack4,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack5,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack6,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMultiTrack1,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMultiTrack2,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMultiTrack3,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMultiTrack4,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMultiTrack5,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMultiTrack6,    CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecType,        COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecPath,        EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutNoSpace,        CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecFormat,      COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecEncoder,     COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecAEncoder,    COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecRescale,     CBEDIT_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecRescaleFilter, COMBO_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutMuxCustom,      EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutSplitFile,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutSplitFileType,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutSplitFileTime,  SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutSplitFileSize,  SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecTrack1,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecTrack2,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecTrack3,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecTrack4,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecTrack5,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutRecTrack6,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->flvTrack1,            CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->flvTrack2,            CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->flvTrack3,            CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->flvTrack4,            CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->flvTrack5,            CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->flvTrack6,            CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFType,         COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFRecPath,      EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFNoSpace,      CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFURL,          EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFFormat,       COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFMCfg,         EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFVBitrate,     SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFVGOPSize,     SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFUseRescale,   CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFIgnoreCompat, CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFRescale,      CBEDIT_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFVEncoder,     COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFVCfg,         EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFABitrate,     SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFTrack1,       CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFTrack2,       CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFTrack3,       CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFTrack4,       CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFTrack5,       CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFTrack6,       CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFAEncoder,     COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutFFACfg,         EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack1Bitrate,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack1Name,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack2Bitrate,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack2Name,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack3Bitrate,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack3Name,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack4Bitrate,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack4Name,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack5Bitrate,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack5Name,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack6Bitrate,  COMBO_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advOutTrack6Name,     EDIT_CHANGED,   OUTPUTS_CHANGED);
	HookWidget(outputUi->advReplayBuf,         CHECK_CHANGED,  OUTPUTS_CHANGED);
	HookWidget(outputUi->advRBSecMax,          SCROLL_CHANGED, OUTPUTS_CHANGED);
	HookWidget(outputUi->advRBMegsMax,         SCROLL_CHANGED, OUTPUTS_CHANGED);
	/* clang-format on */

	outputUi->simpleOutputVBitrate->setSingleStep(50);
	outputUi->simpleOutputVBitrate->setSuffix(" Kbps");
	outputUi->advOutFFVBitrate->setSingleStep(50);
	outputUi->advOutFFVBitrate->setSuffix(" Kbps");
	outputUi->advOutFFABitrate->setSuffix(" Kbps");
	connect(outputUi->outputMode, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->outputMode, &QComboBox::currentIndexChanged, this, &OBSBasicSettings::UpdateAutoRemuxText);
	connect(outputUi->simpleOutputVBitrate, &QSpinBox::valueChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->simpleOutputABitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->advOutTrack1Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->advOutTrack2Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->advOutTrack3Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->advOutTrack4Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->advOutTrack5Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->advOutTrack6Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(outputUi->simpleOutRecQuality, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingQualityChanged);
	connect(outputUi->simpleOutRecQuality, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingQualityLosslessWarning);
	connect(outputUi->simpleOutRecFormat, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleOutStrEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleStreamingEncoderChanged);
	connect(outputUi->simpleOutPreset, &QComboBox::activated, this,
		&OBSBasicSettings::RememberSimpleStreamingPreset);
	connect(outputUi->simpleOutStrEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleOutRecEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleOutRecAEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleOutputVBitrate, &QSpinBox::valueChanged, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleOutputABitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleOutAdvanced, &QCheckBox::toggled, this,
		&OBSBasicSettings::SimpleRecordingEncoderChanged);
	connect(outputUi->simpleReplayBuf, &QGroupBox::toggled, this, &OBSBasicSettings::SimpleReplayBufferChanged);
	connect(outputUi->simpleOutputVBitrate, &QSpinBox::valueChanged, this,
		&OBSBasicSettings::SimpleReplayBufferChanged);
	connect(outputUi->simpleOutputABitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleReplayBufferChanged);
	connect(outputUi->simpleRBSecMax, &QSpinBox::valueChanged, this, &OBSBasicSettings::SimpleReplayBufferChanged);
	connect(outputUi->advOutSplitFile, &QCheckBox::checkStateChanged, this,
		&OBSBasicSettings::AdvOutSplitFileChanged);
	connect(outputUi->advOutSplitFileType, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutSplitFileChanged);
	connect(outputUi->advReplayBuf, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecTrack1, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecTrack2, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecTrack3, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecTrack4, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecTrack5, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecTrack6, &QCheckBox::toggled, this, &OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutTrack1Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutTrack2Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutTrack3Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutTrack4Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutTrack5Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutTrack6Bitrate, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecType, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advOutRecEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvReplayBufferChanged);
	connect(outputUi->advRBSecMax, &QSpinBox::valueChanged, this, &OBSBasicSettings::AdvReplayBufferChanged);

	// GPU scaling filters
	auto addScaleFilter = [&](const char *string, int value) -> void {
		outputUi->advOutRescaleFilter->addItem(QTStr(string), value);
		outputUi->advOutRecRescaleFilter->addItem(QTStr(string), value);
	};

	addScaleFilter("Basic.Settings.Output.Adv.Rescale.Disabled", OBS_SCALE_DISABLE);
	addScaleFilter("Basic.Settings.Video.DownscaleFilter.Bilinear", OBS_SCALE_BILINEAR);
	addScaleFilter("Basic.Settings.Video.DownscaleFilter.Area", OBS_SCALE_AREA);
	addScaleFilter("Basic.Settings.Video.DownscaleFilter.Bicubic", OBS_SCALE_BICUBIC);
	addScaleFilter("Basic.Settings.Video.DownscaleFilter.Lanczos", OBS_SCALE_LANCZOS);

	auto connectScaleFilter = [&](QComboBox *filter, QComboBox *res) -> void {
		connect(filter, &QComboBox::currentIndexChanged, this, [res, filter](int) {
			RescaleBoxes boxes{filter, res};
			output_rescale_ops ops = RescaleOps(&boxes);
			output_rescale_filter_changed(&ops);
		});
	};

	connectScaleFilter(outputUi->advOutRescaleFilter, outputUi->advOutRescale);
	connectScaleFilter(outputUi->advOutRecRescaleFilter, outputUi->advOutRecRescale);
	outputUi->multitrackVideoNoticeBox->setVisible(false);
	outputUi->advOutTrack1->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track1"));
	outputUi->advOutTrack2->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track2"));
	outputUi->advOutTrack3->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track3"));
	outputUi->advOutTrack4->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track4"));
	outputUi->advOutTrack5->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track5"));
	outputUi->advOutTrack6->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track6"));
	outputUi->advOutRecTrack1->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track1"));
	outputUi->advOutRecTrack2->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track2"));
	outputUi->advOutRecTrack3->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track3"));
	outputUi->advOutRecTrack4->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track4"));
	outputUi->advOutRecTrack5->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track5"));
	outputUi->advOutRecTrack6->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track6"));
	outputUi->advOutFFTrack1->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track1"));
	outputUi->advOutFFTrack2->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track2"));
	outputUi->advOutFFTrack3->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track3"));
	outputUi->advOutFFTrack4->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track4"));
	outputUi->advOutFFTrack5->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track5"));
	outputUi->advOutFFTrack6->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Audio.Track6"));
	outputUi->label_31->setAccessibleName(QTStr("Basic.Settings.Output.Adv.Recording.RecType"));

	// Add warning checks to advanced output recording section controls
	connect(outputUi->advOutRecTrack1, &QCheckBox::clicked, this, &OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecTrack2, &QCheckBox::clicked, this, &OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecTrack3, &QCheckBox::clicked, this, &OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecTrack4, &QCheckBox::clicked, this, &OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecTrack5, &QCheckBox::clicked, this, &OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecTrack6, &QCheckBox::clicked, this, &OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecFormat, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutRecCheckWarnings);
	connect(outputUi->advOutRecEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutRecCheckWarnings);

	// Check codec compatibility when format (container) changes
	connect(outputUi->advOutRecFormat, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvOutRecCheckCodecs);

	// Set placeholder used when selection was reset due to incompatibilities
	outputUi->advOutAEncoder->setPlaceholderText(QTStr("CodecCompat.CodecPlaceholder"));
	outputUi->advOutRecEncoder->setPlaceholderText(QTStr("CodecCompat.CodecPlaceholder"));
	outputUi->advOutRecAEncoder->setPlaceholderText(QTStr("CodecCompat.CodecPlaceholder"));
	outputUi->simpleOutRecEncoder->setPlaceholderText(QTStr("CodecCompat.CodecPlaceholder"));
	outputUi->simpleOutRecAEncoder->setPlaceholderText(QTStr("CodecCompat.CodecPlaceholder"));
	outputUi->simpleOutRecFormat->setPlaceholderText(QTStr("CodecCompat.ContainerPlaceholder"));
	auto *outputValidator = new QRegularExpressionValidator(QRegularExpression("\\d{1,5}x\\d{1,5}"), this);
	outputUi->advOutRescale->lineEdit()->setValidator(outputValidator);
	outputUi->advOutRecRescale->lineEdit()->setValidator(outputValidator);
	outputUi->advOutFFRescale->lineEdit()->setValidator(outputValidator);
	connect(outputUi->simpleOutStrAEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::SimpleStreamAudioEncoderChanged);
	connect(outputUi->advOutAEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvAudioEncodersChanged);
	connect(outputUi->advOutRecAEncoder, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::AdvAudioEncodersChanged);
}

/* Builds the widgets of the Audio page, on the page's first use (#7797).
 * audioUi is null until then, like outputUi. */
void OBSBasicSettings::BuildAudioPage()
{
	audioUi = std::make_unique<Ui::OBSBasicSettingsAudio>();

	/* Without a parent first: a scroll area that is created inside the styled
	 * window gets the style of its scroll bars before it is a QScrollArea, so
	 * the theme's rules for one do not match them. */
	auto *content = new QWidget;
	audioUi->setupUi(content);
	auto *layout = new QVBoxLayout(ui->audioPage);
	layout->setContentsMargins(0, 0, 0, 0);
	layout->addWidget(content);

	/* Between the Stream or Output page and the Video page. */
	QWidget *previous = ui->baseResolution->previousInFocusChain();
	while (previous->focusPolicy() == Qt::NoFocus) {
		previous = previous->previousInFocusChain();
	}
	RestoreTabOrder(ui->audioPage, previous);

	// Remove the Advanced Audio section if monitoring is not supported, as the monitoring device selection is the only item in the group box.
	if (!obs_audio_monitoring_available()) {
		delete audioUi->monitoringDeviceLabel;
		audioUi->monitoringDeviceLabel = nullptr;
		delete audioUi->monitoringDevice;
		audioUi->monitoringDevice = nullptr;
	}

#ifndef OBS_SETTINGS_WINDOWS
	delete audioUi->disableAudioDucking;
	audioUi->disableAudioDucking = nullptr;
#endif

	/* clang-format off */
	HookWidget(audioUi->channelSetup,         COMBO_CHANGED,  AUDIO_RESTART);
	HookWidget(audioUi->sampleRate,           COMBO_CHANGED,  AUDIO_RESTART);
	HookWidget(audioUi->audioBackend,         COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->meterDecayRate,       COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->peakMeterType,        COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->desktopAudioDevice1,  COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->desktopAudioDevice2,  COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->auxAudioDevice1,      COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->auxAudioDevice2,      COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->auxAudioDevice3,      COMBO_CHANGED,  AUDIO_CHANGED);
	HookWidget(audioUi->auxAudioDevice4,      COMBO_CHANGED,  AUDIO_CHANGED);
	if (obs_audio_monitoring_available())
		HookWidget(audioUi->monitoringDevice,     COMBO_CHANGED,  AUDIO_CHANGED);
#ifdef OBS_SETTINGS_WINDOWS
	HookWidget(audioUi->disableAudioDucking,  CHECK_CHANGED,  AUDIO_CHANGED);
#endif
	/* clang-format on */

	connect(audioUi->channelSetup, &QComboBox::currentIndexChanged, this, &OBSBasicSettings::SurroundWarning);
	connect(audioUi->channelSetup, &QComboBox::currentIndexChanged, this, &OBSBasicSettings::SpeakerLayoutChanged);
	connect(audioUi->lowLatencyBuffering, &QCheckBox::clicked, this, &OBSBasicSettings::LowLatencyBufferingChanged);
	connect(audioUi->audioBackend, &QComboBox::currentIndexChanged, this, [this]() {
		if (!loading) {
			LoadAudioDevices();
		}
	});

	audioUi->audioMsg->setVisible(false);
}

/* Builds the widgets of the Advanced page, on the page's first use (#7797).
 * advancedUi is null until then, like outputUi. */
void OBSBasicSettings::BuildAdvancedPage()
{
	advancedUi = std::make_unique<Ui::OBSBasicSettingsAdvanced>();

	/* Without a parent first, as in BuildAudioPage(). */
	auto *content = new QWidget;
	advancedUi->setupUi(content);
	auto *layout = new QVBoxLayout(ui->advancedPage);
	layout->setContentsMargins(0, 0, 0, 0);
	layout->addWidget(content);

	/* Between the Video and the Hotkeys page. */
	QWidget *previous = ui->hotkeyFilterSearch->previousInFocusChain();
	while (previous->focusPolicy() == Qt::NoFocus) {
		previous = previous->previousInFocusChain();
	}
	RestoreTabOrder(ui->advancedPage, previous);

	/* All widgets first: the platform's missing ones are deleted after this. */
	/* clang-format off */
	HookWidget(advancedUi->renderer,             COMBO_CHANGED,  ADV_RESTART);
	HookWidget(advancedUi->adapter,              COMBO_CHANGED,  ADV_RESTART);
	HookWidget(advancedUi->colorFormat,          COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->colorSpace,           COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->colorRange,           COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->sdrWhiteLevel,        SCROLL_CHANGED, ADV_CHANGED);
	HookWidget(advancedUi->hdrNominalPeakLevel,  SCROLL_CHANGED, ADV_CHANGED);
	HookWidget(advancedUi->disableOSXVSync,      CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->resetOSXVSync,        CHECK_CHANGED,  ADV_CHANGED);
#ifdef OBS_SETTINGS_BROWSER_HWACCEL
	HookWidget(advancedUi->browserHWAccel,       CHECK_CHANGED,  ADV_RESTART);
#endif
	HookWidget(advancedUi->filenameFormatting,   EDIT_CHANGED,   ADV_CHANGED);
	HookWidget(advancedUi->overwriteIfExists,    CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->simpleRBPrefix,       EDIT_CHANGED,   ADV_CHANGED);
	HookWidget(advancedUi->simpleRBSuffix,       EDIT_CHANGED,   ADV_CHANGED);
	HookWidget(advancedUi->streamDelayEnable,    CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->streamDelaySec,       SCROLL_CHANGED, ADV_CHANGED);
	HookWidget(advancedUi->streamDelayPreserve,  CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->reconnectEnable,      CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->reconnectRetryDelay,  SCROLL_CHANGED, ADV_CHANGED);
	HookWidget(advancedUi->reconnectMaxRetries,  SCROLL_CHANGED, ADV_CHANGED);
	HookWidget(advancedUi->processPriority,      COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->confirmOnExit,        CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->bindToIP,             COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->ipFamily,             COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->enableNewSocketLoop,  CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->enableLowLatencyMode, CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->hotkeyFocusType,      COMBO_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->autoRemux,            CHECK_CHANGED,  ADV_CHANGED);
	HookWidget(advancedUi->dynBitrate,           CHECK_CHANGED,  ADV_CHANGED);
	/* clang-format on */

#define ADD_HOTKEY_FOCUS_TYPE(s) advancedUi->hotkeyFocusType->addItem(QTStr("Basic.Settings.Advanced.Hotkeys." s), s)

	ADD_HOTKEY_FOCUS_TYPE("NeverDisableHotkeys");
	ADD_HOTKEY_FOCUS_TYPE("DisableHotkeysInFocus");
	ADD_HOTKEY_FOCUS_TYPE("DisableHotkeysOutOfFocus");

#undef ADD_HOTKEY_FOCUS_TYPE

#ifdef OBS_SETTINGS_WINDOWS
	static struct ProcessPriority {
		const char *name;
		const char *val;
	} processPriorities[] = {
		{"Basic.Settings.Advanced.General.ProcessPriority.High", "High"},
		{"Basic.Settings.Advanced.General.ProcessPriority.AboveNormal", "AboveNormal"},
		{"Basic.Settings.Advanced.General.ProcessPriority.Normal", "Normal"},
		{"Basic.Settings.Advanced.General.ProcessPriority.BelowNormal", "BelowNormal"},
		{"Basic.Settings.Advanced.General.ProcessPriority.Idle", "Idle"},
	};

	for (ProcessPriority pri : processPriorities) {
		advancedUi->processPriority->addItem(QTStr(pri.name), pri.val);
	}
#else
#ifdef OBS_SETTINGS_RENDERER
	delete advancedUi->adapterLabel;
	delete advancedUi->adapter;

	advancedUi->adapterLabel = nullptr;
	advancedUi->adapter = nullptr;
#else
	delete advancedUi->rendererLabel;
	delete advancedUi->renderer;
	delete advancedUi->adapterLabel;
	delete advancedUi->adapter;

	advancedUi->rendererLabel = nullptr;
	advancedUi->renderer = nullptr;
	advancedUi->adapterLabel = nullptr;
	advancedUi->adapter = nullptr;
#endif
	delete advancedUi->processPriorityLabel;
	delete advancedUi->processPriority;
	delete advancedUi->enableNewSocketLoop;
	delete advancedUi->enableLowLatencyMode;
#ifndef OBS_SETTINGS_BROWSER_HWACCEL
	delete advancedUi->browserHWAccel;
	delete advancedUi->sourcesGroup;
#endif

	advancedUi->processPriorityLabel = nullptr;
	advancedUi->processPriority = nullptr;
	advancedUi->enableNewSocketLoop = nullptr;
	advancedUi->enableLowLatencyMode = nullptr;
#ifndef OBS_SETTINGS_BROWSER_HWACCEL
	advancedUi->browserHWAccel = nullptr;
	advancedUi->sourcesGroup = nullptr;
#endif
#endif

#ifndef OBS_SETTINGS_MACOS_VSYNC
	delete advancedUi->disableOSXVSync;
	delete advancedUi->resetOSXVSync;
	advancedUi->disableOSXVSync = nullptr;
	advancedUi->resetOSXVSync = nullptr;
#endif

	connect(advancedUi->streamDelaySec, &QSpinBox::valueChanged, this,
		&OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(advancedUi->colorFormat, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateColorFormatSpaceWarning);
	connect(advancedUi->colorSpace, &QComboBox::currentIndexChanged, this,
		&OBSBasicSettings::UpdateColorFormatSpaceWarning);
	connect(advancedUi->filenameFormatting, &QLineEdit::textEdited, this,
		&OBSBasicSettings::FilenameFormattingEdited);
#ifdef OBS_SETTINGS_MACOS_VSYNC
	connect(advancedUi->disableOSXVSync, &QCheckBox::clicked, this, &OBSBasicSettings::DisableOSXVSyncClicked);
#endif
	connect(advancedUi->hotkeyFocusType, &QComboBox::currentIndexChanged, this, [this]() {
		if (hotkeyBackgroundBanner) {
			hotkeyBackgroundBanner->Refresh();
		}
	});

	advancedUi->streamDelayEnable->setAccessibleName(QTStr("Basic.Settings.Advanced.StreamDelay"));
	advancedUi->reconnectEnable->setAccessibleName(QTStr("Basic.Settings.Output.Reconnect"));

	advancedUi->advancedMsg->setVisible(false);
	advancedUi->advancedMsg2->setVisible(false);
}

/* The page's widgets exist only now, so they are at the end of the window's tab
 * order. Puts them back after `previous`. */
void OBSBasicSettings::RestoreTabOrder(QWidget *page, QWidget *previous)
{
	QList<QWidget *> widgets;
	for (QWidget *widget = page->nextInFocusChain(); widget != page; widget = widget->nextInFocusChain()) {
		/* setTabOrder() ignores a widget that takes no focus. */
		if (widget->focusPolicy() != Qt::NoFocus && page->isAncestorOf(widget)) {
			widgets.append(widget);
		}
	}

	for (QWidget *widget : widgets) {
		setTabOrder(previous, widget);
		previous = widget;
	}
}

OBSBasicSettings::~OBSBasicSettings()
{
	if (advancedUi) {
		delete advancedUi->filenameFormatting->completer();
	}
	main->EnableOutputs(true);

	App()->UpdateHotkeyFocusSetting();

	EnableThreadedMessageBoxes(false);
}

void OBSBasicSettings::SaveCombo(QComboBox *widget, const char *section, const char *value)
{
	if (WidgetChanged(widget)) {
		config_set_string(main->Config(), section, value, QT_TO_UTF8(widget->currentText()));
	}
}

void OBSBasicSettings::SaveComboData(QComboBox *widget, const char *section, const char *value)
{
	if (WidgetChanged(widget)) {
		QString str = GetComboData(widget);
		config_set_string(main->Config(), section, value, QT_TO_UTF8(str));
	}
}

void OBSBasicSettings::SaveCheckBox(QAbstractButton *widget, const char *section, const char *value, bool invert)
{
	if (WidgetChanged(widget)) {
		bool checked = widget->isChecked();
		if (invert) {
			checked = !checked;
		}

		config_set_bool(main->Config(), section, value, checked);
	}
}

void OBSBasicSettings::SaveEdit(QLineEdit *widget, const char *section, const char *value)
{
	if (WidgetChanged(widget)) {
		config_set_string(main->Config(), section, value, QT_TO_UTF8(widget->text()));
	}
}

void OBSBasicSettings::SaveSpinBox(QSpinBox *widget, const char *section, const char *value)
{
	if (WidgetChanged(widget)) {
		config_set_int(main->Config(), section, value, widget->value());
	}
}

void OBSBasicSettings::SaveText(QPlainTextEdit *widget, const char *section, const char *value)
{
	if (!WidgetChanged(widget)) {
		return;
	}

	auto utf8 = widget->toPlainText().toUtf8();

	OBSDataAutoRelease safe_text = obs_data_create();
	obs_data_set_string(safe_text, "text", utf8.constData());

	config_set_string(main->Config(), section, value, obs_data_get_json(safe_text));
}

std::string DeserializeConfigText(const char *value)
{
	OBSDataAutoRelease data = obs_data_create_from_json(value);
	return obs_data_get_string(data, "text");
}

void OBSBasicSettings::SaveGroupBox(QGroupBox *widget, const char *section, const char *value)
{
	if (WidgetChanged(widget)) {
		config_set_bool(main->Config(), section, value, widget->isChecked());
	}
}

#define CS_PARTIAL_STR QTStr("Basic.Settings.Advanced.Video.ColorRange.Partial")
#define CS_FULL_STR QTStr("Basic.Settings.Advanced.Video.ColorRange.Full")

void OBSBasicSettings::LoadColorRanges()
{
	advancedUi->colorRange->addItem(CS_PARTIAL_STR, "Partial");
	advancedUi->colorRange->addItem(CS_FULL_STR, "Full");
}

#define CS_SRGB_STR QTStr("Basic.Settings.Advanced.Video.ColorSpace.sRGB")
#define CS_709_STR QTStr("Basic.Settings.Advanced.Video.ColorSpace.709")
#define CS_601_STR QTStr("Basic.Settings.Advanced.Video.ColorSpace.601")
#define CS_2100PQ_STR QTStr("Basic.Settings.Advanced.Video.ColorSpace.2100PQ")
#define CS_2100HLG_STR QTStr("Basic.Settings.Advanced.Video.ColorSpace.2100HLG")

void OBSBasicSettings::LoadColorSpaces()
{
	advancedUi->colorSpace->addItem(CS_SRGB_STR, "sRGB");
	advancedUi->colorSpace->addItem(CS_709_STR, "709");
	advancedUi->colorSpace->addItem(CS_601_STR, "601");
	advancedUi->colorSpace->addItem(CS_2100PQ_STR, "2100PQ");
	advancedUi->colorSpace->addItem(CS_2100HLG_STR, "2100HLG");
}

#define CF_NV12_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.NV12")
#define CF_I420_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.I420")
#define CF_I444_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.I444")
#define CF_P010_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.P010")
#define CF_I010_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.I010")
#define CF_P216_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.P216")
#define CF_P416_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.P416")
#define CF_BGRA_STR QTStr("Basic.Settings.Advanced.Video.ColorFormat.BGRA")

void OBSBasicSettings::LoadColorFormats()
{
	advancedUi->colorFormat->addItem(CF_NV12_STR, "NV12");
	advancedUi->colorFormat->addItem(CF_I420_STR, "I420");
	advancedUi->colorFormat->addItem(CF_I444_STR, "I444");
	advancedUi->colorFormat->addItem(CF_P010_STR, "P010");
	advancedUi->colorFormat->addItem(CF_I010_STR, "I010");
	advancedUi->colorFormat->addItem(CF_P216_STR, "P216");
	advancedUi->colorFormat->addItem(CF_P416_STR, "P416");
	advancedUi->colorFormat->addItem(CF_BGRA_STR, "RGB"); // Avoid config break
}

#define AV_FORMAT_DEFAULT_STR QTStr("Basic.Settings.Output.Adv.FFmpeg.FormatDefault")
#define AUDIO_STR QTStr("Basic.Settings.Output.Adv.FFmpeg.FormatAudio")
#define VIDEO_STR QTStr("Basic.Settings.Output.Adv.FFmpeg.FormatVideo")

void OBSBasicSettings::LoadFormats()
{
#define FORMAT_STR(str) QTStr("Basic.Settings.Output.Format." str)
	outputUi->advOutFFFormat->blockSignals(true);

	formats = GetSupportedFormats();

	for (auto &format : formats) {
		bool audio = format.HasAudio();
		bool video = format.HasVideo();

		if (audio || video) {
			QString itemText(format.name);
			if (audio ^ video) {
				itemText += QString(" (%1)").arg(audio ? AUDIO_STR : VIDEO_STR);
			}

			outputUi->advOutFFFormat->addItem(itemText, QVariant::fromValue(format));
		}
	}

	outputUi->advOutFFFormat->model()->sort(0);

	outputUi->advOutFFFormat->insertItem(0, AV_FORMAT_DEFAULT_STR);

	outputUi->advOutFFFormat->blockSignals(false);

	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("FLV"), "flv");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("MKV"), "mkv");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("MP4"), "mp4");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("MOV"), "mov");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("hMP4"), "hybrid_mp4");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("hMOV"), "hybrid_mov");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("fMP4"), "fragmented_mp4");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("fMOV"), "fragmented_mov");
	outputUi->simpleOutRecFormat->addItem(FORMAT_STR("TS"), "mpegts");

	outputUi->advOutRecFormat->addItem(FORMAT_STR("FLV"), "flv");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("MKV"), "mkv");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("MP4"), "mp4");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("MOV"), "mov");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("hMP4"), "hybrid_mp4");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("hMOV"), "hybrid_mov");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("fMP4"), "fragmented_mp4");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("fMOV"), "fragmented_mov");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("TS"), "mpegts");
	outputUi->advOutRecFormat->addItem(FORMAT_STR("HLS"), "hls");

#undef FORMAT_STR
}

static void AddCodec(QComboBox *combo, const FFmpegCodec &codec)
{
	QString itemText;
	if (codec.long_name) {
		itemText = QString("%1 - %2").arg(codec.name, codec.long_name);
	} else {
		itemText = codec.name;
	}

	combo->addItem(itemText, QVariant::fromValue(codec));
}

#define AV_ENCODER_DEFAULT_STR QTStr("Basic.Settings.Output.Adv.FFmpeg.AVEncoderDefault")

static void AddDefaultCodec(QComboBox *combo, const FFmpegFormat &format, FFmpegCodecType codecType)
{
	FFmpegCodec codec = format.GetDefaultEncoder(codecType);

	int existingIdx = FindEncoder(combo, codec.name, codec.id);
	if (existingIdx >= 0) {
		combo->removeItem(existingIdx);
	}

	QString itemText;
	if (codec.long_name) {
		itemText = QString("%1 - %2 (%3)").arg(codec.name, codec.long_name, AV_ENCODER_DEFAULT_STR);
	} else {
		itemText = QString("%1 (%2)").arg(codec.name, AV_ENCODER_DEFAULT_STR);
	}

	combo->addItem(itemText, QVariant::fromValue(codec));
}

#define AV_ENCODER_DISABLE_STR QTStr("Basic.Settings.Output.Adv.FFmpeg.AVEncoderDisable")

void OBSBasicSettings::ReloadCodecs(const FFmpegFormat &format)
{
	outputUi->advOutFFAEncoder->blockSignals(true);
	outputUi->advOutFFVEncoder->blockSignals(true);
	outputUi->advOutFFAEncoder->clear();
	outputUi->advOutFFVEncoder->clear();

	bool ignore_compatibility = outputUi->advOutFFIgnoreCompat->isChecked();
	vector<FFmpegCodec> supportedCodecs = GetFormatCodecs(format, ignore_compatibility);

	for (auto &codec : supportedCodecs) {
		switch (codec.type) {
		case FFmpegCodecType::AUDIO:
			AddCodec(outputUi->advOutFFAEncoder, codec);
			break;
		case FFmpegCodecType::VIDEO:
			AddCodec(outputUi->advOutFFVEncoder, codec);
			break;
		default:
			break;
		}
	}

	if (format.HasAudio()) {
		AddDefaultCodec(outputUi->advOutFFAEncoder, format, FFmpegCodecType::AUDIO);
	}
	if (format.HasVideo()) {
		AddDefaultCodec(outputUi->advOutFFVEncoder, format, FFmpegCodecType::VIDEO);
	}

	outputUi->advOutFFAEncoder->model()->sort(0);
	outputUi->advOutFFVEncoder->model()->sort(0);

	QVariant disable = QVariant::fromValue(FFmpegCodec());

	outputUi->advOutFFAEncoder->insertItem(0, AV_ENCODER_DISABLE_STR, disable);
	outputUi->advOutFFVEncoder->insertItem(0, AV_ENCODER_DISABLE_STR, disable);

	outputUi->advOutFFAEncoder->blockSignals(false);
	outputUi->advOutFFVEncoder->blockSignals(false);
}

void OBSBasicSettings::LoadLanguageList()
{
	const char *currentLang = App()->GetLocale();

	ui->language->clear();

	for (const auto &locale : GetLocaleNames()) {
		int idx = ui->language->count();

		ui->language->addItem(QT_UTF8(locale.second.c_str()), QT_UTF8(locale.first.c_str()));

		if (locale.first == currentLang) {
			ui->language->setCurrentIndex(idx);
		}
	}

	ui->language->model()->sort(0);
}

#ifdef OBS_PLATFORM_HAS_UPDATE_BRANCHES
void TranslateBranchInfo(const QString &name, QString &displayName, QString &description)
{
	QString translatedName = QTStr(QT_TO_UTF8(("Basic.Settings.General.ChannelName." + name)));
	QString translatedDesc = QTStr(QT_TO_UTF8(("Basic.Settings.General.ChannelDescription." + name)));

	if (!translatedName.startsWith("Basic.Settings.")) {
		displayName = translatedName;
	}
	if (!translatedDesc.startsWith("Basic.Settings.")) {
		description = translatedDesc;
	}
}
#endif

void OBSBasicSettings::LoadBranchesList()
{
#ifdef OBS_PLATFORM_HAS_UPDATE_BRANCHES
	bool configBranchRemoved = true;
	QString configBranch = config_get_string(App()->GetAppConfig(), "General", "UpdateBranch");

	for (const UpdateBranch &branch : App()->GetBranches()) {
		if (branch.name == configBranch) {
			configBranchRemoved = false;
		}
		if (!branch.is_visible && branch.name != configBranch) {
			continue;
		}

		QString displayName = branch.display_name;
		QString description = branch.description;

		TranslateBranchInfo(branch.name, displayName, description);
		QString itemDesc = displayName + " - " + description;

		if (!branch.is_enabled) {
			itemDesc.prepend(" ");
			itemDesc.prepend(QTStr("Basic.Settings.General.UpdateChannelDisabled"));
		} else if (branch.name == "stable") {
			itemDesc.append(" ");
			itemDesc.append(QTStr("Basic.Settings.General.UpdateChannelDefault"));
		}

		ui->updateChannelBox->addItem(itemDesc, branch.name);

		// Disable item if branch is disabled
		if (!branch.is_enabled) {
			QStandardItemModel *model = dynamic_cast<QStandardItemModel *>(ui->updateChannelBox->model());
			QStandardItem *item = model->item(ui->updateChannelBox->count() - 1);
			item->setFlags(Qt::NoItemFlags);
		}
	}

	// Fall back to default if not yet set or user-selected branch has been removed
	if (configBranch.isEmpty() || configBranchRemoved) {
		configBranch = "stable";
	}

	int idx = ui->updateChannelBox->findData(configBranch);
	ui->updateChannelBox->setCurrentIndex(idx);
#endif
}

void OBSBasicSettings::LoadGeneralSettings()
{
	loading = true;

	LoadLanguageList();

#ifdef OBS_PLATFORM_HAS_UPDATE_BRANCHES
	bool enableAutoUpdates = config_get_bool(App()->GetAppConfig(), "General", "EnableAutoUpdates");
	ui->enableAutoUpdates->setChecked(enableAutoUpdates);

	LoadBranchesList();
#endif
	bool openStatsOnStartup = config_get_bool(main->Config(), "General", "OpenStatsOnStartup");
	ui->openStatsOnStartup->setChecked(openStatsOnStartup);

#ifdef OBS_SETTINGS_WINDOWS
	if (ui->hideOBSFromCapture) {
		bool hideWindowFromCapture =
			config_get_bool(App()->GetUserConfig(), "BasicWindow", "HideOBSWindowsFromCapture");
		ui->hideOBSFromCapture->setChecked(hideWindowFromCapture);

		connect(ui->hideOBSFromCapture, &QCheckBox::checkStateChanged, this,
			&OBSBasicSettings::HideOBSWindowWarning);
	}
#endif

	bool recordWhenStreaming = config_get_bool(App()->GetUserConfig(), "BasicWindow", "RecordWhenStreaming");
	ui->recordWhenStreaming->setChecked(recordWhenStreaming);

	bool keepRecordStreamStops =
		config_get_bool(App()->GetUserConfig(), "BasicWindow", "KeepRecordingWhenStreamStops");
	ui->keepRecordStreamStops->setChecked(keepRecordStreamStops);

	bool replayWhileStreaming =
		config_get_bool(App()->GetUserConfig(), "BasicWindow", "ReplayBufferWhileStreaming");
	ui->replayWhileStreaming->setChecked(replayWhileStreaming);

	bool keepReplayStreamStops =
		config_get_bool(App()->GetUserConfig(), "BasicWindow", "KeepReplayBufferStreamStops");
	ui->keepReplayStreamStops->setChecked(keepReplayStreamStops);

	bool systemTrayEnabled = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayEnabled");
	ui->systemTrayEnabled->setChecked(systemTrayEnabled);

	bool systemTrayWhenStarted = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayWhenStarted");
	ui->systemTrayWhenStarted->setChecked(systemTrayWhenStarted);

	bool systemTrayAlways = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayMinimizeToTray");
	ui->systemTrayAlways->setChecked(systemTrayAlways);

	bool saveProjectors = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SaveProjectors");
	ui->saveProjectors->setChecked(saveProjectors);

	bool closeProjectors = config_get_bool(App()->GetUserConfig(), "BasicWindow", "CloseExistingProjectors");
	ui->closeProjectors->setChecked(closeProjectors);

	bool snappingEnabled = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SnappingEnabled");
	ui->snappingEnabled->setChecked(snappingEnabled);

	bool screenSnapping = config_get_bool(App()->GetUserConfig(), "BasicWindow", "ScreenSnapping");
	ui->screenSnapping->setChecked(screenSnapping);

	bool centerSnapping = config_get_bool(App()->GetUserConfig(), "BasicWindow", "CenterSnapping");
	ui->centerSnapping->setChecked(centerSnapping);

	bool sourceSnapping = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SourceSnapping");
	ui->sourceSnapping->setChecked(sourceSnapping);

	double snapDistance = config_get_double(App()->GetUserConfig(), "BasicWindow", "SnapDistance");
	ui->snapDistance->setValue(snapDistance);

	bool warnBeforeStreamStart = config_get_bool(App()->GetUserConfig(), "BasicWindow", "WarnBeforeStartingStream");
	ui->warnBeforeStreamStart->setChecked(warnBeforeStreamStart);

	bool spacingHelpersEnabled = config_get_bool(App()->GetUserConfig(), "BasicWindow", "SpacingHelpersEnabled");
	ui->previewSpacingHelpers->setChecked(spacingHelpersEnabled);

	bool warnBeforeStreamStop = config_get_bool(App()->GetUserConfig(), "BasicWindow", "WarnBeforeStoppingStream");
	ui->warnBeforeStreamStop->setChecked(warnBeforeStreamStop);

	bool warnBeforeRecordStop = config_get_bool(App()->GetUserConfig(), "BasicWindow", "WarnBeforeStoppingRecord");
	ui->warnBeforeRecordStop->setChecked(warnBeforeRecordStop);

	bool hideProjectorCursor = config_get_bool(App()->GetUserConfig(), "BasicWindow", "HideProjectorCursor");
	ui->hideProjectorCursor->setChecked(hideProjectorCursor);

	bool projectorAlwaysOnTop = config_get_bool(App()->GetUserConfig(), "BasicWindow", "ProjectorAlwaysOnTop");
	ui->projectorAlwaysOnTop->setChecked(projectorAlwaysOnTop);

	bool overflowHide = config_get_bool(App()->GetUserConfig(), "BasicWindow", "OverflowHidden");
	ui->overflowHide->setChecked(overflowHide);

	bool overflowAlwaysVisible = config_get_bool(App()->GetUserConfig(), "BasicWindow", "OverflowAlwaysVisible");
	ui->overflowAlwaysVisible->setChecked(overflowAlwaysVisible);

	bool overflowSelectionHide = config_get_bool(App()->GetUserConfig(), "BasicWindow", "OverflowSelectionHidden");
	ui->overflowSelectionHide->setChecked(overflowSelectionHide);

	bool safeAreas = config_get_bool(App()->GetUserConfig(), "BasicWindow", "ShowSafeAreas");
	ui->previewSafeAreas->setChecked(safeAreas);

	bool automaticSearch = config_get_bool(App()->GetUserConfig(), "General", "AutomaticCollectionSearch");
	ui->automaticSearch->setChecked(automaticSearch);

	bool doubleClickSwitch = config_get_bool(App()->GetUserConfig(), "BasicWindow", "TransitionOnDoubleClick");
	ui->doubleClickSwitch->setChecked(doubleClickSwitch);

	bool studioPortraitLayout = config_get_bool(App()->GetUserConfig(), "BasicWindow", "StudioPortraitLayout");
	ui->studioPortraitLayout->setChecked(studioPortraitLayout);

	bool prevProgLabels = config_get_bool(App()->GetUserConfig(), "BasicWindow", "StudioModeLabels");
	ui->prevProgLabelToggle->setChecked(prevProgLabels);

	bool multiviewMouseSwitch = config_get_bool(App()->GetUserConfig(), "BasicWindow", "MultiviewMouseSwitch");
	ui->multiviewMouseSwitch->setChecked(multiviewMouseSwitch);

	bool multiviewDrawNames = config_get_bool(App()->GetUserConfig(), "BasicWindow", "MultiviewDrawNames");
	ui->multiviewDrawNames->setChecked(multiviewDrawNames);

	bool multiviewDrawAreas = config_get_bool(App()->GetUserConfig(), "BasicWindow", "MultiviewDrawAreas");
	ui->multiviewDrawAreas->setChecked(multiviewDrawAreas);

	ui->multiviewLayout->clear();
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.Horizontal.Top"),
				     static_cast<int>(MultiviewLayout::HORIZONTAL_TOP_8_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.Horizontal.Bottom"),
				     static_cast<int>(MultiviewLayout::HORIZONTAL_BOTTOM_8_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.Vertical.Left"),
				     static_cast<int>(MultiviewLayout::VERTICAL_LEFT_8_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.Vertical.Right"),
				     static_cast<int>(MultiviewLayout::VERTICAL_RIGHT_8_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.Horizontal.18Scene.Top"),
				     static_cast<int>(MultiviewLayout::HORIZONTAL_TOP_18_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.Horizontal.Extended.Top"),
				     static_cast<int>(MultiviewLayout::HORIZONTAL_TOP_24_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.4Scene"),
				     static_cast<int>(MultiviewLayout::SCENES_ONLY_4_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.9Scene"),
				     static_cast<int>(MultiviewLayout::SCENES_ONLY_9_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.16Scene"),
				     static_cast<int>(MultiviewLayout::SCENES_ONLY_16_SCENES));
	ui->multiviewLayout->addItem(QTStr("Basic.Settings.General.MultiviewLayout.25Scene"),
				     static_cast<int>(MultiviewLayout::SCENES_ONLY_25_SCENES));

	ui->multiviewLayout->setCurrentIndex(ui->multiviewLayout->findData(
		QVariant::fromValue(config_get_int(App()->GetUserConfig(), "BasicWindow", "MultiviewLayout"))));

	prevLangIndex = ui->language->currentIndex();

	if (obs_video_active()) {
		ui->language->setEnabled(false);
	}

	loading = false;
}

void OBSBasicSettings::LoadRendererList()
{
#ifdef OBS_SETTINGS_RENDERER
	const char *renderer = config_get_string(App()->GetAppConfig(), "Video", "Renderer");
#ifdef OBS_SETTINGS_WINDOWS
	advancedUi->renderer->addItem(QString("Direct3D 11"), QString("Direct3D 11"));
	if (opt_allow_opengl || strcmp(renderer, "OpenGL") == 0) {
		advancedUi->renderer->addItem(QString("OpenGL"), QString("OpenGL"));
	}
#else
	advancedUi->renderer->addItem(QString("OpenGL"), QString("OpenGL"));
	advancedUi->renderer->addItem(QTStr("Basic.Settings.Video.Renderer.Experimental").arg("Metal"),
				      QString("Metal"));
#endif
	int index = advancedUi->renderer->findData(QString(renderer));
	if (index == -1) {
		index = 0;
	}

	// the video adapter selection is not currently implemented, hide for now
	// to avoid user confusion. was previously protected by
	// if (strcmp(renderer, "OpenGL") == 0)
	delete advancedUi->adapter;
	delete advancedUi->adapterLabel;
	advancedUi->adapter = nullptr;
	advancedUi->adapterLabel = nullptr;

	advancedUi->renderer->setCurrentIndex(index);
#endif
}

static string ResString(uint32_t cx, uint32_t cy)
{
	stringstream res;
	res << cx << "x" << cy;
	return res.str();
}

/* some nice default output resolution vals */
static const double vals[] = {1.0, 1.25, (1.0 / 0.75), 1.5, (1.0 / 0.6), 1.75, 2.0, 2.25, 2.5, 2.75, 3.0};

static const size_t numVals = sizeof(vals) / sizeof(double);

void OBSBasicSettings::PopulateAdvOutputRescaleLists(uint32_t out_cx, uint32_t out_cy)
{
	if (!out_cx || !out_cy) {
		out_cx = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "BaseCX"));
		out_cy = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "BaseCY"));
	}

	QString advRescale = outputUi->advOutRescale->lineEdit()->text();
	QString advRecRescale = outputUi->advOutRecRescale->lineEdit()->text();
	QString advFFRescale = outputUi->advOutFFRescale->lineEdit()->text();

	QSignalBlocker s1(outputUi->advOutRescale);
	QSignalBlocker s2(outputUi->advOutRecRescale);
	QSignalBlocker s3(outputUi->advOutFFRescale);

	outputUi->advOutRescale->clear();
	outputUi->advOutRecRescale->clear();
	outputUi->advOutFFRescale->clear();

	for (size_t idx = 0; idx < numVals; idx++) {
		uint32_t outDownscaleCX = uint32_t(double(out_cx) / vals[idx]);
		uint32_t outDownscaleCY = uint32_t(double(out_cy) / vals[idx]);
		outDownscaleCX &= 0xFFFFFFFE;
		outDownscaleCY &= 0xFFFFFFFE;

		string outRes = ResString(outDownscaleCX, outDownscaleCY);
		outputUi->advOutRescale->addItem(outRes.c_str());
		outputUi->advOutRecRescale->addItem(outRes.c_str());
		outputUi->advOutFFRescale->addItem(outRes.c_str());
	}

	string res = ResString(out_cx, out_cy);
	if (advRescale.isEmpty()) {
		advRescale = res.c_str();
	}
	if (advRecRescale.isEmpty()) {
		advRecRescale = res.c_str();
	}
	if (advFFRescale.isEmpty()) {
		advFFRescale = res.c_str();
	}

	outputUi->advOutRescale->lineEdit()->setText(advRescale);
	outputUi->advOutRecRescale->lineEdit()->setText(advRecRescale);
	outputUi->advOutFFRescale->lineEdit()->setText(advFFRescale);
}

void OBSBasicSettings::ResetDownscales(uint32_t cx, uint32_t cy, bool ignoreAllSignals)
{
	const bool outputInitialized = tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output);
	QString advRescale;
	QString advRecRescale;
	QString advFFRescale;
	QString oldOutputRes;
	string bestScale;
	int bestPixelDiff = 0x7FFFFFFF;
	uint32_t out_cx = outputCX;
	uint32_t out_cy = outputCY;

	if (outputInitialized) {
		advRescale = outputUi->advOutRescale->lineEdit()->text();
		advRecRescale = outputUi->advOutRecRescale->lineEdit()->text();
		advFFRescale = outputUi->advOutFFRescale->lineEdit()->text();
	}

	bool lockedOutputRes = !ui->outputResolution->isEditable();

	if (!lockedOutputRes) {
		ui->outputResolution->blockSignals(true);
		ui->outputResolution->clear();
	}
	if (outputInitialized) {
		if (ignoreAllSignals) {
			outputUi->advOutRescale->blockSignals(true);
			outputUi->advOutRecRescale->blockSignals(true);
			outputUi->advOutFFRescale->blockSignals(true);
		}
		outputUi->advOutRescale->clear();
		outputUi->advOutRecRescale->clear();
		outputUi->advOutFFRescale->clear();
	}

	if (!out_cx || !out_cy) {
		out_cx = cx;
		out_cy = cy;
		oldOutputRes = ui->baseResolution->lineEdit()->text();
	} else {
		oldOutputRes = QString::number(out_cx) + "x" + QString::number(out_cy);
	}

	for (size_t idx = 0; idx < numVals; idx++) {
		uint32_t downscaleCX = uint32_t(double(cx) / vals[idx]);
		uint32_t downscaleCY = uint32_t(double(cy) / vals[idx]);
		uint32_t outDownscaleCX = uint32_t(double(out_cx) / vals[idx]);
		uint32_t outDownscaleCY = uint32_t(double(out_cy) / vals[idx]);

		downscaleCX &= 0xFFFFFFFC;
		downscaleCY &= 0xFFFFFFFE;
		outDownscaleCX &= 0xFFFFFFFE;
		outDownscaleCY &= 0xFFFFFFFE;

		string res = ResString(downscaleCX, downscaleCY);
		string outRes = ResString(outDownscaleCX, outDownscaleCY);
		if (!lockedOutputRes) {
			ui->outputResolution->addItem(res.c_str());
		}
		if (outputInitialized) {
			outputUi->advOutRescale->addItem(outRes.c_str());
			outputUi->advOutRecRescale->addItem(outRes.c_str());
			outputUi->advOutFFRescale->addItem(outRes.c_str());
		}

		/* always try to find the closest output resolution to the
		 * previously set output resolution */
		int newPixelCount = int(downscaleCX * downscaleCY);
		int oldPixelCount = int(out_cx * out_cy);
		int diff = abs(newPixelCount - oldPixelCount);

		if (diff < bestPixelDiff) {
			bestScale = res;
			bestPixelDiff = diff;
		}
	}

	string res = ResString(cx, cy);

	if (!lockedOutputRes) {
		float baseAspect = float(cx) / float(cy);
		float outputAspect = float(out_cx) / float(out_cy);
		bool closeAspect = close_float(baseAspect, outputAspect, 0.01f);

		if (closeAspect) {
			ui->outputResolution->lineEdit()->setText(oldOutputRes);
			on_outputResolution_editTextChanged(oldOutputRes);
		} else {
			ui->outputResolution->lineEdit()->setText(bestScale.c_str());
			on_outputResolution_editTextChanged(bestScale.c_str());
		}

		ui->outputResolution->blockSignals(false);

		if (!closeAspect) {
			ui->outputResolution->setProperty("changed", QVariant(true));
			videoChanged = true;
		}
	}

	if (outputInitialized) {
		if (advRescale.isEmpty()) {
			advRescale = res.c_str();
		}
		if (advRecRescale.isEmpty()) {
			advRecRescale = res.c_str();
		}
		if (advFFRescale.isEmpty()) {
			advFFRescale = res.c_str();
		}

		outputUi->advOutRescale->lineEdit()->setText(advRescale);
		outputUi->advOutRecRescale->lineEdit()->setText(advRecRescale);
		outputUi->advOutFFRescale->lineEdit()->setText(advFFRescale);

		if (ignoreAllSignals) {
			outputUi->advOutRescale->blockSignals(false);
			outputUi->advOutRecRescale->blockSignals(false);
			outputUi->advOutFFRescale->blockSignals(false);
		}
	}
}

void OBSBasicSettings::LoadDownscaleFilters()
{
	QString downscaleFilter = ui->downscaleFilter->currentData().toString();
	if (downscaleFilter.isEmpty()) {
		downscaleFilter = config_get_string(main->Config(), "Video", "ScaleType");
	}

	ui->downscaleFilter->clear();
	if (ui->baseResolution->currentText() == ui->outputResolution->currentText()) {
		ui->downscaleFilter->setEnabled(false);
		ui->downscaleFilter->addItem(QTStr("Basic.Settings.Video.DownscaleFilter.Unavailable"),
					     downscaleFilter);
	} else {
		ui->downscaleFilter->setEnabled(true);
		ui->downscaleFilter->addItem(QTStr("Basic.Settings.Video.DownscaleFilter.Bilinear"),
					     QT_UTF8("bilinear"));
		ui->downscaleFilter->addItem(QTStr("Basic.Settings.Video.DownscaleFilter.Area"), QT_UTF8("area"));
		ui->downscaleFilter->addItem(QTStr("Basic.Settings.Video.DownscaleFilter.Bicubic"), QT_UTF8("bicubic"));
		ui->downscaleFilter->addItem(QTStr("Basic.Settings.Video.DownscaleFilter.Lanczos"), QT_UTF8("lanczos"));

		if (downscaleFilter == "bilinear") {
			ui->downscaleFilter->setCurrentIndex(0);
		} else if (downscaleFilter == "lanczos") {
			ui->downscaleFilter->setCurrentIndex(3);
		} else if (downscaleFilter == "area") {
			ui->downscaleFilter->setCurrentIndex(1);
		} else {
			ui->downscaleFilter->setCurrentIndex(2);
		}
	}
}

void OBSBasicSettings::LoadResolutionLists()
{
	uint32_t cx = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "BaseCX"));
	uint32_t cy = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "BaseCY"));
	uint32_t out_cx = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "OutputCX"));
	uint32_t out_cy = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "OutputCY"));

	ui->baseResolution->clear();

	auto addRes = [this](uint32_t cx, uint32_t cy) {
		QString res = ResString(cx, cy).c_str();
		if (ui->baseResolution->findText(res) == -1) {
			ui->baseResolution->addItem(res);
		}
	};

	for (QScreen *screen : QGuiApplication::screens()) {
		QSize as = screen->size();
		uint32_t as_width = static_cast<uint32_t>(as.width());
		uint32_t as_height = static_cast<uint32_t>(as.height());

		// Calculate physical screen resolution based on the virtual screen resolution
		// They might differ if scaling is enabled, e.g. for HiDPI screens
		as_width = static_cast<uint32_t>(round(as_width * screen->devicePixelRatio()));
		as_height = static_cast<uint32_t>(round(as_height * screen->devicePixelRatio()));

		addRes(as_width, as_height);
	}

	addRes(1920, 1080);
	addRes(1280, 720);

	string outputResString = ResString(out_cx, out_cy);

	ui->baseResolution->lineEdit()->setText(ResString(cx, cy).c_str());

	RecalcOutputResPixels(outputResString.c_str());
	ResetDownscales(cx, cy);

	// No guarantee that outputResolution is editable, e.g., Facebook Live.
	if (ui->outputResolution->isEditable()) {
		ui->outputResolution->lineEdit()->setText(outputResString.c_str());
	}

	auto aspect = aspect_ratio(cx, cy);

	ui->baseAspect->setText(
		QTStr("AspectRatio").arg(QString::number(std::get<0>(aspect)), QString::number(std::get<1>(aspect))));
}

static inline void LoadFPSCommon(OBSBasic *main, Ui::OBSBasicSettings *ui)
{
	const char *val = config_get_string(main->Config(), "Video", "FPSCommon");

	int idx = ui->fpsCommon->findText(val);
	if (idx == -1) {
		idx = 4;
	}
	ui->fpsCommon->setCurrentIndex(idx);
}

static inline void LoadFPSInteger(OBSBasic *main, Ui::OBSBasicSettings *ui)
{
	int val = static_cast<int>(config_get_uint(main->Config(), "Video", "FPSInt"));
	ui->fpsInteger->setValue(val);
}

static inline void LoadFPSFraction(OBSBasic *main, Ui::OBSBasicSettings *ui)
{
	int num = static_cast<int>(config_get_uint(main->Config(), "Video", "FPSNum"));
	int den = static_cast<int>(config_get_uint(main->Config(), "Video", "FPSDen"));

	ui->fpsNumerator->setValue(num);
	ui->fpsDenominator->setValue(den);
}

void OBSBasicSettings::LoadFPSData()
{
	LoadFPSCommon(main, ui.get());
	LoadFPSInteger(main, ui.get());
	LoadFPSFraction(main, ui.get());

	int fpsType = static_cast<int>(config_get_uint(main->Config(), "Video", "FPSType"));
	if (fpsType > 2) {
		fpsType = 0;
	}

	ui->fpsType->setCurrentIndex(fpsType);
	ui->fpsTypes->setCurrentIndex(fpsType);
}

void OBSBasicSettings::LoadVideoSettings()
{
	loading = true;

	if (obs_video_active()) {
		ui->videoPage->setEnabled(false);
		ui->videoMsg->setText(QTStr("Basic.Settings.Video.CurrentlyActive"));
	}

	LoadResolutionLists();
	LoadFPSData();
	LoadDownscaleFilters();

	loading = false;
}

static inline bool IsSurround(const char *speakers)
{
	static const char *surroundLayouts[] = {"2.1", "4.0", "4.1", "5.1", "7.1", nullptr};

	if (!speakers || !*speakers) {
		return false;
	}

	const char **curLayout = surroundLayouts;
	for (; *curLayout; ++curLayout) {
		if (strcmp(*curLayout, speakers) == 0) {
			return true;
		}
	}

	return false;
}

void OBSBasicSettings::LoadSimpleOutputSettings()
{
	const char *path = config_get_string(main->Config(), "SimpleOutput", "FilePath");
	bool noSpace = config_get_bool(main->Config(), "SimpleOutput", "FileNameWithoutSpace");
	const char *format = config_get_string(main->Config(), "SimpleOutput", "RecFormat2");
	int videoBitrate = static_cast<int>(config_get_uint(main->Config(), "SimpleOutput", "VBitrate"));
	const char *streamEnc = config_get_string(main->Config(), "SimpleOutput", "StreamEncoder");
	const char *streamAudioEnc = config_get_string(main->Config(), "SimpleOutput", "StreamAudioEncoder");
	int audioBitrate = static_cast<int>(config_get_uint(main->Config(), "SimpleOutput", "ABitrate"));
	bool advanced = config_get_bool(main->Config(), "SimpleOutput", "UseAdvanced");
	const char *preset_value = config_get_string(main->Config(), "SimpleOutput", "Preset");
	const char *qsvPreset = config_get_string(main->Config(), "SimpleOutput", "QSVPreset");
	const char *nvPreset = config_get_string(main->Config(), "SimpleOutput", "NVENCPreset2");
	const char *amdPreset = config_get_string(main->Config(), "SimpleOutput", "AMDPreset");
	const char *amdAV1Preset = config_get_string(main->Config(), "SimpleOutput", "AMDAV1Preset");
	const char *custom = config_get_string(main->Config(), "SimpleOutput", "x264Settings");
	const char *recQual = config_get_string(main->Config(), "SimpleOutput", "RecQuality");
	const char *recEnc = config_get_string(main->Config(), "SimpleOutput", "RecEncoder");
	const char *recAudioEnc = config_get_string(main->Config(), "SimpleOutput", "RecAudioEncoder");
	const char *muxCustom = config_get_string(main->Config(), "SimpleOutput", "MuxerCustom");
	bool replayBuf = config_get_bool(main->Config(), "SimpleOutput", "RecRB");
	int rbTime = static_cast<int>(config_get_int(main->Config(), "SimpleOutput", "RecRBTime"));
	int rbSize = static_cast<int>(config_get_int(main->Config(), "SimpleOutput", "RecRBSize"));
	int tracks = static_cast<int>(config_get_int(main->Config(), "SimpleOutput", "RecTracks"));

	outputUi->simpleOutRecTrack1->setChecked(tracks & (1 << 0));
	outputUi->simpleOutRecTrack2->setChecked(tracks & (1 << 1));
	outputUi->simpleOutRecTrack3->setChecked(tracks & (1 << 2));
	outputUi->simpleOutRecTrack4->setChecked(tracks & (1 << 3));
	outputUi->simpleOutRecTrack5->setChecked(tracks & (1 << 4));
	outputUi->simpleOutRecTrack6->setChecked(tracks & (1 << 5));

	curPreset = preset_value;
	curQSVPreset = qsvPreset;
	curNVENCPreset = nvPreset;
	curAMDPreset = amdPreset;
	curAMDAV1Preset = amdAV1Preset;

	bool isOpus = strcmp(streamAudioEnc, "opus") == 0;
	audioBitrate = isOpus ? FindClosestAvailableSimpleOpusBitrate(audioBitrate)
			      : FindClosestAvailableSimpleAACBitrate(audioBitrate);

	outputUi->simpleOutputPath->setText(path);
	outputUi->simpleNoSpace->setChecked(noSpace);
	outputUi->simpleOutputVBitrate->setValue(videoBitrate);

	int idx = outputUi->simpleOutRecFormat->findData(format);
	outputUi->simpleOutRecFormat->setCurrentIndex(idx);

	PopulateSimpleBitrates(outputUi->simpleOutputABitrate, isOpus);

	const char *speakers = config_get_string(main->Config(), "Audio", "ChannelSetup");

	// restrict list of bitrates when multichannel is OFF
	if (!IsSurround(speakers)) {
		RestrictResetBitrates({outputUi->simpleOutputABitrate}, 320);
	}

	SetComboByName(outputUi->simpleOutputABitrate, QString::number(audioBitrate));

	outputUi->simpleOutAdvanced->setChecked(advanced);
	outputUi->simpleStreamLowLatency->setChecked(
		config_get_bool(main->Config(), "SimpleOutput", "StreamLowLatency"));
	outputUi->simpleOutCustom->setText(custom);

	idx = outputUi->simpleOutRecQuality->findData(QString(recQual));
	if (idx == -1) {
		idx = 0;
	}
	outputUi->simpleOutRecQuality->setCurrentIndex(idx);

	idx = outputUi->simpleOutStrEncoder->findData(QString(streamEnc));
	if (idx == -1) {
		idx = 0;
	}
	outputUi->simpleOutStrEncoder->setCurrentIndex(idx);

	idx = outputUi->simpleOutStrAEncoder->findData(QString(streamAudioEnc));
	if (idx == -1) {
		idx = 0;
	}
	outputUi->simpleOutStrAEncoder->setCurrentIndex(idx);

	idx = outputUi->simpleOutRecEncoder->findData(QString(recEnc));
	outputUi->simpleOutRecEncoder->setCurrentIndex(idx);

	idx = outputUi->simpleOutRecAEncoder->findData(QString(recAudioEnc));
	outputUi->simpleOutRecAEncoder->setCurrentIndex(idx);

	outputUi->simpleOutMuxCustom->setText(muxCustom);

	outputUi->simpleReplayBuf->setChecked(replayBuf);
	outputUi->simpleRBSecMax->setValue(rbTime);
	outputUi->simpleRBMegsMax->setValue(rbSize);

	SimpleStreamingEncoderChanged();
}

static inline QString makeFormatToolTip()
{
	static const char *format_list[][2] = {
		{"CCYY", "FilenameFormatting.TT.CCYY"}, {"YY", "FilenameFormatting.TT.YY"},
		{"MM", "FilenameFormatting.TT.MM"},     {"DD", "FilenameFormatting.TT.DD"},
		{"hh", "FilenameFormatting.TT.hh"},     {"mm", "FilenameFormatting.TT.mm"},
		{"ss", "FilenameFormatting.TT.ss"},     {"%", "FilenameFormatting.TT.Percent"},
		{"a", "FilenameFormatting.TT.a"},       {"A", "FilenameFormatting.TT.A"},
		{"b", "FilenameFormatting.TT.b"},       {"B", "FilenameFormatting.TT.B"},
		{"d", "FilenameFormatting.TT.d"},       {"H", "FilenameFormatting.TT.H"},
		{"I", "FilenameFormatting.TT.I"},       {"m", "FilenameFormatting.TT.m"},
		{"M", "FilenameFormatting.TT.M"},       {"p", "FilenameFormatting.TT.p"},
		{"s", "FilenameFormatting.TT.s"},       {"S", "FilenameFormatting.TT.S"},
		{"y", "FilenameFormatting.TT.y"},       {"Y", "FilenameFormatting.TT.Y"},
		{"z", "FilenameFormatting.TT.z"},       {"Z", "FilenameFormatting.TT.Z"},
		{"FPS", "FilenameFormatting.TT.FPS"},   {"CRES", "FilenameFormatting.TT.CRES"},
		{"ORES", "FilenameFormatting.TT.ORES"}, {"VF", "FilenameFormatting.TT.VF"},
	};

	QString html = "<table>";

	for (auto f : format_list) {
		html += "<tr><th align='left'>%";
		html += f[0];
		html += "</th><td>";
		html += QTStr(f[1]);
		html += "</td></tr>";
	}

	html += "</table>";
	return html;
}

void OBSBasicSettings::LoadAdvOutputStreamingSettings()
{
	const char *rescaleRes = config_get_string(main->Config(), "AdvOut", "RescaleRes");
	int rescaleFilter = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RescaleFilter"));
	int trackIndex = static_cast<int>(config_get_int(main->Config(), "AdvOut", "TrackIndex"));
	int audioMixes = static_cast<int>(config_get_int(main->Config(), "AdvOut", "StreamMultiTrackAudioMixes"));
	outputUi->advOutRescale->setCurrentText(rescaleRes);

	int idx = outputUi->advOutRescaleFilter->findData(rescaleFilter);
	if (idx != -1) {
		outputUi->advOutRescaleFilter->setCurrentIndex(idx);
	}

	RescaleBoxes rescaleBoxes{outputUi->advOutRescaleFilter, outputUi->advOutRescale};
	output_rescale_ops rescaleOps = RescaleOps(&rescaleBoxes);
	output_rescale_filter_changed(&rescaleOps);

	switch (trackIndex) {
	case 1:
		outputUi->advOutTrack1->setChecked(true);
		break;
	case 2:
		outputUi->advOutTrack2->setChecked(true);
		break;
	case 3:
		outputUi->advOutTrack3->setChecked(true);
		break;
	case 4:
		outputUi->advOutTrack4->setChecked(true);
		break;
	case 5:
		outputUi->advOutTrack5->setChecked(true);
		break;
	case 6:
		outputUi->advOutTrack6->setChecked(true);
		break;
	}
	outputUi->advOutMultiTrack1->setChecked(audioMixes & (1 << 0));
	outputUi->advOutMultiTrack2->setChecked(audioMixes & (1 << 1));
	outputUi->advOutMultiTrack3->setChecked(audioMixes & (1 << 2));
	outputUi->advOutMultiTrack4->setChecked(audioMixes & (1 << 3));
	outputUi->advOutMultiTrack5->setChecked(audioMixes & (1 << 4));
	outputUi->advOutMultiTrack6->setChecked(audioMixes & (1 << 5));

	obs_service_t *service_obj = main->GetService();
	const char *service_protocol = nullptr;
	service_protocol = obs_service_get_protocol(service_obj);
	SwapMultiTrack(service_protocol);
}

OBSPropertiesView *OBSBasicSettings::CreateEncoderPropertyView(const char *encoder, const char *path, bool changed)
{
	OBSDataAutoRelease settings = obs_encoder_defaults(encoder);
	OBSPropertiesView *view;

	if (path) {
		const OBSBasic *basic = OBSBasic::Get();
		const OBSProfile &currentProfile = basic->GetCurrentProfile();

		const std::filesystem::path jsonFilePath = currentProfile.path / std::filesystem::u8path(path);

		if (!jsonFilePath.empty()) {
			obs_data_t *saved_settings =
				obs_data_create_from_json_file_safe(jsonFilePath.u8string().c_str(), "bak");
			obs_data_apply(settings, saved_settings);
			obs_data_release(saved_settings);
		}
	}

	view = new OBSPropertiesView(settings.Get(), encoder, (PropertiesReloadCallback)obs_get_encoder_properties,
				     170);
	view->setFrameShape(QFrame::NoFrame);
	view->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Minimum);
	view->setProperty("changed", QVariant(changed));
	view->setScrolling(false);
	QObject::connect(view, &OBSPropertiesView::Changed, this, &OBSBasicSettings::OutputsChanged);

	return view;
}

static bool settings_combo_has_encoder(const char *id, void *param)
{
	return static_cast<QComboBox *>(param)->findData(QT_UTF8(id)) != -1;
}

struct SettingsRecordingAudio {
	QComboBox *combo;
	QString format;
	QString streamEncoder;
};

static bool settings_recording_audio_has_encoder(const char *id, void *param)
{
	auto *recording = static_cast<SettingsRecordingAudio *>(param);
	if (!settings_combo_has_encoder(id, recording->combo)) {
		return false;
	}
	const string encoder = strcmp(id, "none") == 0 ? recording->streamEncoder.toStdString() : id;
	if (encoder.empty()) {
		return false;
	}
	const char *codec = obs_get_encoder_codec(encoder.c_str());
	if (!codec) {
		return false;
	}
	return ContainerSupportsCodec(recording->format.toStdString(), codec) ||
	       (!IsBuiltinCodec(codec) &&
		FFCodecAndFormatCompatible(codec, GetFormatExt(QT_TO_UTF8(recording->format)).c_str()));
}

/* Preserve all offered IDs; compensate only for a missing one,
 * without modifying the profile until the user saves. */
static bool settings_select_adv_audio_encoder(QComboBox *combo, const char *type,
					      SettingsRecordingAudio *recording = nullptr)
{
	// Preserve explicit selections, including "none". Existing format
	// validation handles an offered but incompatible choice.
	if (type && SetComboByValue(combo, type)) {
		return false;
	}
	const char *selected = recording
				       ? adv_audio_encoder_select(type, settings_recording_audio_has_encoder, recording)
				       : adv_audio_encoder_select(type, settings_combo_has_encoder, combo);
	if (!selected) {
		combo->setCurrentIndex(-1);
		return false;
	}
	SetComboByValue(combo, selected);
	combo->setProperty("changed", QVariant(true));
	blog(LOG_WARNING, "Settings: audio encoder '%s' is not available, showing '%s' instead", type ? type : "",
	     selected);
	return true;
}

/* Selects the profile's encoder `type` in an Advanced output encoder list.
 * A profile can name an encoder the list does not offer (made on another
 * machine, or its plugin is gone; obsproject/obs-studio#3531). The list then
 * showed whatever came first, over "No properties available", and OK only
 * said "No Encoder Selected". Select the fallback Advanced output uses when
 * the service does not take an encoder instead (x264 for most), marked
 * changed so that saving the output settings writes what the list shows.
 * The profile itself is not touched until then. Returns the encoder the list
 * shows; with no fallback in the list, its first entry. */
static QString settings_select_adv_encoder(QComboBox *combo, const char *type)
{
	const char *fallbacks[] = {adv_video_encoder_fallback(type), "obs_x264", nullptr};
	const char *selected = encoder_list_select(type, fallbacks, settings_combo_has_encoder, combo);

	if (selected && selected == type) {
		SetComboByValue(combo, type);
		return QT_UTF8(type);
	}

	combo->setCurrentIndex(selected ? combo->findData(QT_UTF8(selected)) : 0);
	combo->setProperty("changed", QVariant(true));

	QString shown = combo->currentData().toString();
	blog(LOG_WARNING, "Settings: encoder '%s' is not available, showing '%s' instead", type ? type : "",
	     QT_TO_UTF8(shown));
	return shown;
}

void OBSBasicSettings::LoadAdvOutputStreamingEncoderProperties()
{
	const char *type = config_get_string(main->Config(), "AdvOut", "Encoder");

	curAdvStreamEncoder = type;

	if (!SetComboByValue(outputUi->advOutEncoder, type)) {
		uint32_t caps = obs_get_encoder_caps(type);
		if ((caps & ENCODER_HIDE_FLAGS) != 0) {
			QString encName = QT_UTF8(obs_encoder_get_display_name(type));
			if (caps & OBS_ENCODER_CAP_DEPRECATED) {
				encName += " (" + QTStr("Deprecated") + ")";
			}

			outputUi->advOutEncoder->insertItem(0, encName, QT_UTF8(type));
			SetComboByValue(outputUi->advOutEncoder, type);
		}
	}

	QString encoder = settings_select_adv_encoder(outputUi->advOutEncoder, type);
	bool fellBack = encoder != QT_UTF8(type);

	/* streamEncoder.json holds the profile encoder's settings. */
	delete streamEncoderProps;
	streamEncoderProps =
		CreateEncoderPropertyView(QT_TO_UTF8(encoder), fellBack ? nullptr : "streamEncoder.json", fellBack);
	streamEncoderProps->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Minimum);
	outputUi->advOutEncoderLayout->addWidget(streamEncoderProps);

	connect(streamEncoderProps, &OBSPropertiesView::Changed, this, &OBSBasicSettings::UpdateStreamDelayEstimate);
	connect(streamEncoderProps, &OBSPropertiesView::Changed, this, &OBSBasicSettings::AdvReplayBufferChanged);

	UpdateStreamDelayEstimate();
}

void OBSBasicSettings::LoadAdvOutputRecordingSettings()
{
	const char *type = config_get_string(main->Config(), "AdvOut", "RecType");
	const char *format = config_get_string(main->Config(), "AdvOut", "RecFormat2");
	const char *path = config_get_string(main->Config(), "AdvOut", "RecFilePath");
	bool noSpace = config_get_bool(main->Config(), "AdvOut", "RecFileNameWithoutSpace");
	const char *rescaleRes = config_get_string(main->Config(), "AdvOut", "RecRescaleRes");
	int rescaleFilter = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RecRescaleFilter"));
	const char *muxCustom = config_get_string(main->Config(), "AdvOut", "RecMuxerCustom");
	int tracks = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RecTracks"));
	int flvTrack = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FLVTrack"));
	bool splitFile = config_get_bool(main->Config(), "AdvOut", "RecSplitFile");
	const char *splitFileType = config_get_string(main->Config(), "AdvOut", "RecSplitFileType");
	int splitFileTime = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RecSplitFileTime"));
	int splitFileSize = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RecSplitFileSize"));

	int typeIndex = (astrcmpi(type, "FFmpeg") == 0) ? 1 : 0;
	outputUi->advOutRecType->setCurrentIndex(typeIndex);
	outputUi->advOutRecPath->setText(path);
	outputUi->advOutNoSpace->setChecked(noSpace);
	outputUi->advOutRecRescale->setCurrentText(rescaleRes);
	int idx = outputUi->advOutRecRescaleFilter->findData(rescaleFilter);
	if (idx != -1) {
		outputUi->advOutRecRescaleFilter->setCurrentIndex(idx);
	}
	outputUi->advOutMuxCustom->setText(muxCustom);

	idx = outputUi->advOutRecFormat->findData(format);
	outputUi->advOutRecFormat->setCurrentIndex(idx);

	outputUi->advOutRecTrack1->setChecked(tracks & (1 << 0));
	outputUi->advOutRecTrack2->setChecked(tracks & (1 << 1));
	outputUi->advOutRecTrack3->setChecked(tracks & (1 << 2));
	outputUi->advOutRecTrack4->setChecked(tracks & (1 << 3));
	outputUi->advOutRecTrack5->setChecked(tracks & (1 << 4));
	outputUi->advOutRecTrack6->setChecked(tracks & (1 << 5));

	if (astrcmpi(splitFileType, "Size") == 0) {
		idx = 1;
	} else if (astrcmpi(splitFileType, "Manual") == 0) {
		idx = 2;
	} else {
		idx = 0;
	}
	outputUi->advOutSplitFile->setChecked(splitFile);
	outputUi->advOutSplitFileType->setCurrentIndex(idx);
	outputUi->advOutSplitFileTime->setValue(splitFileTime);
	outputUi->advOutSplitFileSize->setValue(splitFileSize);

	switch (flvTrack) {
	case 1:
		outputUi->flvTrack1->setChecked(true);
		break;
	case 2:
		outputUi->flvTrack2->setChecked(true);
		break;
	case 3:
		outputUi->flvTrack3->setChecked(true);
		break;
	case 4:
		outputUi->flvTrack4->setChecked(true);
		break;
	case 5:
		outputUi->flvTrack5->setChecked(true);
		break;
	case 6:
		outputUi->flvTrack6->setChecked(true);
		break;
	default:
		outputUi->flvTrack1->setChecked(true);
		break;
	}
}

void OBSBasicSettings::LoadAdvOutputRecordingEncoderProperties()
{
	const char *type = config_get_string(main->Config(), "AdvOut", "RecEncoder");

	curAdvRecordEncoder = type;

	if (!SetComboByValue(outputUi->advOutRecEncoder, type)) {
		uint32_t caps = obs_get_encoder_caps(type);
		if ((caps & ENCODER_HIDE_FLAGS) != 0) {
			QString encName = QT_UTF8(obs_encoder_get_display_name(type));
			if (caps & OBS_ENCODER_CAP_DEPRECATED) {
				encName += " (" + QTStr("Deprecated") + ")";
			}

			outputUi->advOutRecEncoder->insertItem(1, encName, QT_UTF8(type));
			SetComboByValue(outputUi->advOutRecEncoder, type);
		}
	}

	/* Without a fallback in the list: "(Use stream encoder)". */
	QString encoder = settings_select_adv_encoder(outputUi->advOutRecEncoder, type);
	bool fellBack = encoder != QT_UTF8(type);

	delete recordEncoderProps;
	recordEncoderProps = nullptr;

	if (encoder != "none") {
		/* recordEncoder.json holds the profile encoder's settings. */
		recordEncoderProps = CreateEncoderPropertyView(QT_TO_UTF8(encoder),
							       fellBack ? nullptr : "recordEncoder.json", fellBack);
		recordEncoderProps->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Minimum);
		outputUi->advOutRecEncoderProps->layout()->addWidget(recordEncoderProps);
		connect(recordEncoderProps, &OBSPropertiesView::Changed, this,
			&OBSBasicSettings::AdvReplayBufferChanged);
	}
}

static void SelectFormat(QComboBox *combo, const char *name, const char *mimeType)
{
	FFmpegFormat format{name, mimeType};

	for (int i = 0; i < combo->count(); i++) {
		QVariant v = combo->itemData(i);
		if (!v.isNull()) {
			if (format == v.value<FFmpegFormat>()) {
				combo->setCurrentIndex(i);
				return;
			}
		}
	}

	combo->setCurrentIndex(0);
}

static void SelectEncoder(QComboBox *combo, const char *name, int id)
{
	int idx = FindEncoder(combo, name, id);
	if (idx >= 0) {
		combo->setCurrentIndex(idx);
	}
}

void OBSBasicSettings::LoadAdvOutputFFmpegSettings()
{
	bool saveFile = config_get_bool(main->Config(), "AdvOut", "FFOutputToFile");
	const char *path = config_get_string(main->Config(), "AdvOut", "FFFilePath");
	bool noSpace = config_get_bool(main->Config(), "AdvOut", "FFFileNameWithoutSpace");
	const char *url = config_get_string(main->Config(), "AdvOut", "FFURL");
	const char *format = config_get_string(main->Config(), "AdvOut", "FFFormat");
	const char *mimeType = config_get_string(main->Config(), "AdvOut", "FFFormatMimeType");
	const char *muxCustom = config_get_string(main->Config(), "AdvOut", "FFMCustom");
	int videoBitrate = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FFVBitrate"));
	int gopSize = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FFVGOPSize"));
	bool rescale = config_get_bool(main->Config(), "AdvOut", "FFRescale");
	bool codecCompat = config_get_bool(main->Config(), "AdvOut", "FFIgnoreCompat");
	const char *rescaleRes = config_get_string(main->Config(), "AdvOut", "FFRescaleRes");
	const char *vEncoder = config_get_string(main->Config(), "AdvOut", "FFVEncoder");
	int vEncoderId = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FFVEncoderId"));
	const char *vEncCustom = config_get_string(main->Config(), "AdvOut", "FFVCustom");
	int audioBitrate = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FFABitrate"));
	int audioMixes = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FFAudioMixes"));
	const char *aEncoder = config_get_string(main->Config(), "AdvOut", "FFAEncoder");
	int aEncoderId = static_cast<int>(config_get_int(main->Config(), "AdvOut", "FFAEncoderId"));
	const char *aEncCustom = config_get_string(main->Config(), "AdvOut", "FFACustom");

	outputUi->advOutFFType->setCurrentIndex(saveFile ? 0 : 1);
	outputUi->advOutFFRecPath->setText(QT_UTF8(path));
	outputUi->advOutFFNoSpace->setChecked(noSpace);
	outputUi->advOutFFURL->setText(QT_UTF8(url));
	SelectFormat(outputUi->advOutFFFormat, format, mimeType);
	outputUi->advOutFFMCfg->setText(muxCustom);
	outputUi->advOutFFVBitrate->setValue(videoBitrate);
	outputUi->advOutFFVGOPSize->setValue(gopSize);
	outputUi->advOutFFUseRescale->setChecked(rescale);
	outputUi->advOutFFIgnoreCompat->setChecked(codecCompat);
	outputUi->advOutFFRescale->setEnabled(rescale);
	outputUi->advOutFFRescale->setCurrentText(rescaleRes);
	SelectEncoder(outputUi->advOutFFVEncoder, vEncoder, vEncoderId);
	outputUi->advOutFFVCfg->setText(vEncCustom);
	outputUi->advOutFFABitrate->setValue(audioBitrate);
	SelectEncoder(outputUi->advOutFFAEncoder, aEncoder, aEncoderId);
	outputUi->advOutFFACfg->setText(aEncCustom);

	outputUi->advOutFFTrack1->setChecked(audioMixes & (1 << 0));
	outputUi->advOutFFTrack2->setChecked(audioMixes & (1 << 1));
	outputUi->advOutFFTrack3->setChecked(audioMixes & (1 << 2));
	outputUi->advOutFFTrack4->setChecked(audioMixes & (1 << 3));
	outputUi->advOutFFTrack5->setChecked(audioMixes & (1 << 4));
	outputUi->advOutFFTrack6->setChecked(audioMixes & (1 << 5));
}

void OBSBasicSettings::LoadAdvOutputAudioSettings()
{
	int track1Bitrate = static_cast<int>(config_get_uint(main->Config(), "AdvOut", "Track1Bitrate"));
	int track2Bitrate = static_cast<int>(config_get_uint(main->Config(), "AdvOut", "Track2Bitrate"));
	int track3Bitrate = static_cast<int>(config_get_uint(main->Config(), "AdvOut", "Track3Bitrate"));
	int track4Bitrate = static_cast<int>(config_get_uint(main->Config(), "AdvOut", "Track4Bitrate"));
	int track5Bitrate = static_cast<int>(config_get_uint(main->Config(), "AdvOut", "Track5Bitrate"));
	int track6Bitrate = static_cast<int>(config_get_uint(main->Config(), "AdvOut", "Track6Bitrate"));
	const char *name1 = config_get_string(main->Config(), "AdvOut", "Track1Name");
	const char *name2 = config_get_string(main->Config(), "AdvOut", "Track2Name");
	const char *name3 = config_get_string(main->Config(), "AdvOut", "Track3Name");
	const char *name4 = config_get_string(main->Config(), "AdvOut", "Track4Name");
	const char *name5 = config_get_string(main->Config(), "AdvOut", "Track5Name");
	const char *name6 = config_get_string(main->Config(), "AdvOut", "Track6Name");

	const char *encoder_id = config_get_string(main->Config(), "AdvOut", "AudioEncoder");
	const char *rec_encoder_id = config_get_string(main->Config(), "AdvOut", "RecAudioEncoder");

	PopulateAdvancedBitrates({outputUi->advOutTrack1Bitrate, outputUi->advOutTrack2Bitrate,
				  outputUi->advOutTrack3Bitrate, outputUi->advOutTrack4Bitrate,
				  outputUi->advOutTrack5Bitrate, outputUi->advOutTrack6Bitrate},
				 encoder_id, strcmp(rec_encoder_id, "none") != 0 ? rec_encoder_id : encoder_id);

	track1Bitrate = FindClosestAvailableAudioBitrate(outputUi->advOutTrack1Bitrate, track1Bitrate);
	track2Bitrate = FindClosestAvailableAudioBitrate(outputUi->advOutTrack2Bitrate, track2Bitrate);
	track3Bitrate = FindClosestAvailableAudioBitrate(outputUi->advOutTrack3Bitrate, track3Bitrate);
	track4Bitrate = FindClosestAvailableAudioBitrate(outputUi->advOutTrack4Bitrate, track4Bitrate);
	track5Bitrate = FindClosestAvailableAudioBitrate(outputUi->advOutTrack5Bitrate, track5Bitrate);
	track6Bitrate = FindClosestAvailableAudioBitrate(outputUi->advOutTrack6Bitrate, track6Bitrate);

	// restrict list of bitrates when multichannel is OFF
	const char *speakers = config_get_string(main->Config(), "Audio", "ChannelSetup");

	// restrict list of bitrates when multichannel is OFF
	if (!IsSurround(speakers)) {
		RestrictResetBitrates({outputUi->advOutTrack1Bitrate, outputUi->advOutTrack2Bitrate,
				       outputUi->advOutTrack3Bitrate, outputUi->advOutTrack4Bitrate,
				       outputUi->advOutTrack5Bitrate, outputUi->advOutTrack6Bitrate},
				      320);
	}

	SetComboByName(outputUi->advOutTrack1Bitrate, QString::number(track1Bitrate));
	SetComboByName(outputUi->advOutTrack2Bitrate, QString::number(track2Bitrate));
	SetComboByName(outputUi->advOutTrack3Bitrate, QString::number(track3Bitrate));
	SetComboByName(outputUi->advOutTrack4Bitrate, QString::number(track4Bitrate));
	SetComboByName(outputUi->advOutTrack5Bitrate, QString::number(track5Bitrate));
	SetComboByName(outputUi->advOutTrack6Bitrate, QString::number(track6Bitrate));

	outputUi->advOutTrack1Name->setText(name1);
	outputUi->advOutTrack2Name->setText(name2);
	outputUi->advOutTrack3Name->setText(name3);
	outputUi->advOutTrack4Name->setText(name4);
	outputUi->advOutTrack5Name->setText(name5);
	outputUi->advOutTrack6Name->setText(name6);
}

void OBSBasicSettings::LoadOutputSettings()
{
	loading = true;

	ResetEncoders();

	const char *mode = config_get_string(main->Config(), "Output", "Mode");

	int modeIdx = astrcmpi(mode, "Advanced") == 0 ? 1 : 0;
	outputUi->outputMode->setCurrentIndex(modeIdx);

	LoadSimpleOutputSettings();
	LoadAdvOutputStreamingSettings();
	LoadAdvOutputStreamingEncoderProperties();

	const char *type = config_get_string(main->Config(), "AdvOut", "AudioEncoder");
	bool audioFallback = settings_select_adv_audio_encoder(outputUi->advOutAEncoder, type);

	LoadAdvOutputRecordingSettings();
	LoadAdvOutputRecordingEncoderProperties();
	type = config_get_string(main->Config(), "AdvOut", "RecAudioEncoder");
	SettingsRecordingAudio recording{outputUi->advOutRecAEncoder,
					 outputUi->advOutRecFormat->currentData().toString(),
					 outputUi->advOutAEncoder->currentData().toString()};
	audioFallback |= settings_select_adv_audio_encoder(outputUi->advOutRecAEncoder, type, &recording);
	if (audioFallback && modeIdx == 1 && !obs_video_active()) {
		outputsChanged = true;
		EnableApplyButton(true);
	}
	LoadAdvOutputFFmpegSettings();
	LoadAdvOutputAudioSettings();

	bool replayBuf = config_get_bool(main->Config(), "AdvOut", "RecRB");
	int rbTime = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RecRBTime"));
	int rbSize = static_cast<int>(config_get_int(main->Config(), "AdvOut", "RecRBSize"));
	outputUi->advReplayBuf->setChecked(replayBuf);
	outputUi->advRBSecMax->setValue(rbTime);
	outputUi->advRBMegsMax->setValue(rbSize);

	if (obs_video_active()) {
		outputUi->outputMode->setEnabled(false);
		outputUi->outputModeLabel->setEnabled(false);
		outputUi->simpleOutStrEncoderLabel->setEnabled(false);
		outputUi->simpleOutStrEncoder->setEnabled(false);
		outputUi->simpleOutStrAEncoderLabel->setEnabled(false);
		outputUi->simpleOutStrAEncoder->setEnabled(false);
		outputUi->simpleRecordingGroupBox->setEnabled(false);
		outputUi->simpleReplayBuf->setEnabled(false);
		outputUi->advOutTopContainer->setEnabled(false);
		outputUi->advOutRecTopContainer->setEnabled(false);
		outputUi->advOutRecTypeContainer->setEnabled(false);
		outputUi->advOutputAudioTracksTab->setEnabled(false);
	}

	loading = false;
}

void OBSBasicSettings::SetAdvOutputFFmpegEnablement(FFmpegCodecType encoderType, bool enabled, bool enableEncoder)
{
	bool rescale = config_get_bool(main->Config(), "AdvOut", "FFRescale");

	switch (encoderType) {
	case FFmpegCodecType::VIDEO:
		outputUi->advOutFFVBitrate->setEnabled(enabled);
		outputUi->advOutFFVGOPSize->setEnabled(enabled);
		outputUi->advOutFFUseRescale->setEnabled(enabled);
		outputUi->advOutFFRescale->setEnabled(enabled && rescale);
		outputUi->advOutFFVEncoder->setEnabled(enabled || enableEncoder);
		outputUi->advOutFFVCfg->setEnabled(enabled);
		break;
	case FFmpegCodecType::AUDIO:
		outputUi->advOutFFABitrate->setEnabled(enabled);
		outputUi->advOutFFAEncoder->setEnabled(enabled || enableEncoder);
		outputUi->advOutFFACfg->setEnabled(enabled);
		outputUi->advOutFFTrack1->setEnabled(enabled);
		outputUi->advOutFFTrack2->setEnabled(enabled);
		outputUi->advOutFFTrack3->setEnabled(enabled);
		outputUi->advOutFFTrack4->setEnabled(enabled);
		outputUi->advOutFFTrack5->setEnabled(enabled);
		outputUi->advOutFFTrack6->setEnabled(enabled);
	default:
		break;
	}
}

static inline void LoadListValue(QComboBox *widget, const char *text, const char *val)
{
	widget->addItem(QT_UTF8(text), QT_UTF8(val));
}

void OBSBasicSettings::LoadListValues(QComboBox *widget, obs_property_t *prop, int index)
{
	widget->clear();
	size_t count = prop ? obs_property_list_item_count(prop) : 0;
	const char *propName = prop ? obs_property_name(prop) : "device_id";
	if (!propName || !*propName) {
		propName = "device_id";
	}

	OBSSourceAutoRelease source = obs_get_output_source(static_cast<uint32_t>(index));
	const char *deviceId = nullptr;
	OBSDataAutoRelease settings = nullptr;

	if (source) {
		settings = obs_source_get_settings(source);
		if (settings) {
			deviceId = obs_data_get_string(settings, propName);
		}
	}

	widget->addItem(QTStr("Basic.Settings.Audio.Disabled"), "disabled");

	for (size_t i = 0; i < count; i++) {
		const char *name = obs_property_list_item_name(prop, i);
		const char *val = obs_property_list_item_string(prop, i);
		LoadListValue(widget, name, val);
	}

	if (deviceId && *deviceId) {
		QVariant var(QT_UTF8(deviceId));
		int idx = widget->findData(var);
		if (idx != -1) {
			widget->setCurrentIndex(idx);
		} else {
			widget->insertItem(0,
					   QTStr("Basic.Settings.Audio."
						 "UnknownAudioDevice"),
					   var);
			widget->setCurrentIndex(0);
			HighlightGroupBoxLabel(audioUi->audioDevicesGroupBox, widget, "errorLabel");
		}
	}
}

void OBSBasicSettings::LoadAudioDevices()
{
	const QString selectedBackend = audioUi->audioBackend ? audioUi->audioBackend->currentData().toString()
							      : QString();
	std::string inputPropName;
	const std::string resolvedInputId =
		AudioBackendInfo::ResolveInputSource(selectedBackend.isEmpty() ? nullptr : QT_TO_UTF8(selectedBackend),
						     App()->InputAudioSource(), &inputPropName);
	const char *input_id = resolvedInputId.c_str();
	const char *output_id = App()->OutputAudioSource();

	OBSProperties input_props = obs_get_source_properties(input_id);
	OBSProperties output_props = obs_get_source_properties(output_id);

	if (input_props) {
		obs_property_t *inputs = inputPropName.empty() ? nullptr
							       : obs_properties_get(input_props, inputPropName.c_str());
		LoadListValues(audioUi->auxAudioDevice1, inputs, 3);
		LoadListValues(audioUi->auxAudioDevice2, inputs, 4);
		LoadListValues(audioUi->auxAudioDevice3, inputs, 5);
		LoadListValues(audioUi->auxAudioDevice4, inputs, 6);
	}

	if (output_props) {
		obs_property_t *outputs = obs_properties_get(output_props, "device_id");
		LoadListValues(audioUi->desktopAudioDevice1, outputs, 1);
		LoadListValues(audioUi->desktopAudioDevice2, outputs, 2);
	}

	if (obs_video_active()) {
		audioUi->sampleRate->setEnabled(false);
		audioUi->channelSetup->setEnabled(false);
		if (audioUi->audioBackend) {
			audioUi->audioBackend->setEnabled(false);
		}
	}
}

#define NBSP "\xC2\xA0"

void OBSBasicSettings::LoadAudioSources()
{
	if (audioUi->audioSourceLayout->rowCount() > 0) {
		QLayoutItem *forDeletion = audioUi->audioSourceLayout->takeAt(0);
		forDeletion->widget()->deleteLater();
		delete forDeletion;
	}
	auto layout = new QFormLayout();
	layout->setVerticalSpacing(15);
	layout->setFieldGrowthPolicy(QFormLayout::AllNonFixedFieldsGrow);

	audioSourceSignals.clear();
	audioSources.clear();

	auto widget = new QWidget();
	widget->setLayout(layout);
	audioUi->audioSourceLayout->addRow(widget);

	const char *enablePtm = Str("Basic.Settings.Audio.EnablePushToMute");
	const char *ptmDelay = Str("Basic.Settings.Audio.PushToMuteDelay");
	const char *enablePtt = Str("Basic.Settings.Audio.EnablePushToTalk");
	const char *pttDelay = Str("Basic.Settings.Audio.PushToTalkDelay");
	auto AddSource = [&](obs_source_t *source) {
		if (!(obs_source_get_output_flags(source) & OBS_SOURCE_AUDIO)) {
			return true;
		}

		auto form = new QFormLayout();
		form->setVerticalSpacing(0);
		form->setHorizontalSpacing(5);
		form->setFieldGrowthPolicy(QFormLayout::AllNonFixedFieldsGrow);

		auto ptmCB = new SilentUpdateCheckBox();
		ptmCB->setText(enablePtm);
		ptmCB->setChecked(obs_source_push_to_mute_enabled(source));
		form->addRow(ptmCB);

		auto ptmSB = new SilentUpdateSpinBox();
		ptmSB->setSuffix(NBSP "ms");
		ptmSB->setRange(0, INT_MAX);
		ptmSB->setValue(static_cast<int>(obs_source_get_push_to_mute_delay(source)));
		form->addRow(ptmDelay, ptmSB);

		auto pttCB = new SilentUpdateCheckBox();
		pttCB->setText(enablePtt);
		pttCB->setChecked(obs_source_push_to_talk_enabled(source));
		form->addRow(pttCB);

		auto pttSB = new SilentUpdateSpinBox();
		pttSB->setSuffix(NBSP "ms");
		pttSB->setRange(0, INT_MAX);
		pttSB->setValue(static_cast<int>(obs_source_get_push_to_talk_delay(source)));
		form->addRow(pttDelay, pttSB);

		HookWidget(ptmCB, CHECK_CHANGED, AUDIO_CHANGED);
		HookWidget(ptmSB, SCROLL_CHANGED, AUDIO_CHANGED);
		HookWidget(pttCB, CHECK_CHANGED, AUDIO_CHANGED);
		HookWidget(pttSB, SCROLL_CHANGED, AUDIO_CHANGED);

		audioSourceSignals.reserve(audioSourceSignals.size() + 4);

		auto handler = obs_source_get_signal_handler(source);
		audioSourceSignals.emplace_back(
			handler, "push_to_mute_changed",
			[](void *handler_data, calldata_t *param) {
				auto checkBox = static_cast<SilentUpdateCheckBox *>(handler_data);
				bool enabled = calldata_bool(param, "enabled");
				QMetaObject::invokeMethod(checkBox, &SilentUpdateCheckBox::setCheckedSilently, enabled);
			},
			ptmCB);
		audioSourceSignals.emplace_back(
			handler, "push_to_mute_delay",
			[](void *handler_data, calldata_t *param) {
				auto spinBox = static_cast<SilentUpdateSpinBox *>(handler_data);
				auto delay = static_cast<int>(calldata_int(param, "delay"));
				QMetaObject::invokeMethod(spinBox, &SilentUpdateSpinBox::setValueSilently, delay);
			},
			ptmSB);
		audioSourceSignals.emplace_back(
			handler, "push_to_talk_changed",
			[](void *handler_data, calldata_t *param) {
				auto checkBox = static_cast<SilentUpdateCheckBox *>(handler_data);
				bool enabled = calldata_bool(param, "enabled");
				QMetaObject::invokeMethod(checkBox, &SilentUpdateCheckBox::setCheckedSilently, enabled);
			},
			pttCB);
		audioSourceSignals.emplace_back(
			handler, "push_to_talk_delay",
			[](void *handler_data, calldata_t *param) {
				auto spinBox = static_cast<SilentUpdateSpinBox *>(handler_data);
				auto delay = static_cast<int>(calldata_int(param, "delay"));
				QMetaObject::invokeMethod(spinBox, &SilentUpdateSpinBox::setValueSilently, delay);
			},
			pttSB);

		audioSources.emplace_back(OBSGetWeakRef(source), ptmCB, ptmSB, pttCB, pttSB);

		auto label = new OBSSourceLabel(source);
		TruncateLabel(label, label->text());
		label->setMinimumSize(QSize(170, 0));
		label->setAlignment(Qt::AlignRight | Qt::AlignTrailing | Qt::AlignVCenter);
		connect(label, &OBSSourceLabel::removed, this,
			[this]() { QMetaObject::invokeMethod(this, &OBSBasicSettings::ReloadAudioSources); });
		connect(label, &OBSSourceLabel::destroyed, this,
			[this]() { QMetaObject::invokeMethod(this, &OBSBasicSettings::ReloadAudioSources); });

		layout->addRow(label, form);
		return true;
	};

	using AddSource_t = decltype(AddSource);
	obs_enum_sources(
		[](void *handler_data, obs_source_t *source) {
			auto &AddSource = *static_cast<AddSource_t *>(handler_data);
			if (!obs_source_removed(source)) {
				AddSource(source);
			}
			return true;
		},
		static_cast<void *>(&AddSource));

	if (layout->rowCount() == 0) {
		audioUi->audioHotkeysGroupBox->hide();
	} else {
		audioUi->audioHotkeysGroupBox->show();
	}
}

static void PopulateAudioBackendCombo(QComboBox *combo, config_t *config, const char *defaultInputSource)
{
	if (!combo) {
		return;
	}
	combo->clear();
	const auto backends = AudioBackendInfo::AvailableBackends(defaultInputSource);
	for (const auto &entry : backends) {
		combo->addItem(QT_UTF8(entry.label.c_str()), QT_UTF8(entry.id.c_str()));
	}
	const std::string savedBackend =
		AudioBackendInfo::NormalizeConfiguredId(config_get_string(config, "Audio", "Backend"));
	const int backendIdx = combo->findData(QT_UTF8(savedBackend.c_str()));
	combo->setCurrentIndex(backendIdx >= 0 ? backendIdx : 0);
}

static AudioBackendInfo::ResolvedBackend PersistAndResolveAudioBackend(QComboBox *combo, config_t *config,
								       const char *defaultInputSource, bool changed)
{
	const QString selectedBackend = combo ? combo->currentData().toString() : QString();
	const std::string normalized = AudioBackendInfo::NormalizeConfiguredId(
		selectedBackend.isEmpty() ? nullptr : QT_TO_UTF8(selectedBackend));
	if (combo && changed) {
		config_set_string(config, "Audio", "Backend", normalized.c_str());
		AudioBackendInfo::SetConfiguredBackend(normalized.c_str());
	}
	return AudioBackendInfo::ResolveBackend(normalized.c_str(), defaultInputSource);
}

/* The Advanced group of the Audio page. */
void OBSBasicSettings::LoadAudioAdvancedSettings()
{
	if (obs_audio_monitoring_available()) {
		QString monDevName = config_get_string(main->Config(), "Audio", "MonitoringDeviceName");
		QString monDevId = config_get_string(main->Config(), "Audio", "MonitoringDeviceId");
		if (!SetComboByValue(audioUi->monitoringDevice, monDevId)) {
			SetInvalidValue(audioUi->monitoringDevice, monDevName, monDevId);
		}
	}
#ifdef OBS_SETTINGS_WINDOWS
	bool disableAudioDucking = config_get_bool(App()->GetAppConfig(), "Audio", "DisableAudioDucking");
	audioUi->disableAudioDucking->setChecked(disableAudioDucking);
#endif
}

void OBSBasicSettings::LoadAudioSettings()
{
	uint32_t sampleRate = static_cast<uint32_t>(config_get_uint(main->Config(), "Audio", "SampleRate"));
	const char *speakers = config_get_string(main->Config(), "Audio", "ChannelSetup");
	double meterDecayRate = config_get_double(main->Config(), "Audio", "MeterDecayRate");
	int peakMeterTypeIdx = static_cast<int>(config_get_uint(main->Config(), "Audio", "PeakMeterType"));
	bool enableLLAudioBuffering = config_get_bool(App()->GetUserConfig(), "Audio", "LowLatencyAudioBuffering");

	loading = true;

	const char *str;
	if (sampleRate == 48000) {
		str = "48 kHz";
	} else {
		str = "44.1 kHz";
	}

	int sampleRateIdx = audioUi->sampleRate->findText(str);
	if (sampleRateIdx != -1) {
		audioUi->sampleRate->setCurrentIndex(sampleRateIdx);
	}

	if (strcmp(speakers, "Mono") == 0) {
		audioUi->channelSetup->setCurrentIndex(0);
	} else if (strcmp(speakers, "2.1") == 0) {
		audioUi->channelSetup->setCurrentIndex(2);
	} else if (strcmp(speakers, "4.0") == 0) {
		audioUi->channelSetup->setCurrentIndex(3);
	} else if (strcmp(speakers, "4.1") == 0) {
		audioUi->channelSetup->setCurrentIndex(4);
	} else if (strcmp(speakers, "5.1") == 0) {
		audioUi->channelSetup->setCurrentIndex(5);
	} else if (strcmp(speakers, "7.1") == 0) {
		audioUi->channelSetup->setCurrentIndex(6);
	} else {
		audioUi->channelSetup->setCurrentIndex(1);
	}

	if (meterDecayRate == VOLUME_METER_DECAY_MEDIUM) {
		audioUi->meterDecayRate->setCurrentIndex(1);
	} else if (meterDecayRate == VOLUME_METER_DECAY_SLOW) {
		audioUi->meterDecayRate->setCurrentIndex(2);
	} else {
		audioUi->meterDecayRate->setCurrentIndex(0);
	}

	audioUi->peakMeterType->setCurrentIndex(peakMeterTypeIdx);
	audioUi->lowLatencyBuffering->setChecked(enableLLAudioBuffering);

	PopulateAudioBackendCombo(audioUi->audioBackend, main->Config(), App()->InputAudioSource());

	LoadAudioDevices();
	LoadAudioSources();

	LoadAudioAdvancedSettings();

	loading = false;
}

void OBSBasicSettings::UpdateColorFormatSpaceWarning()
{
	const QString format = advancedUi->colorFormat->currentData().toString();
	switch (advancedUi->colorSpace->currentIndex()) {
	case 3: /* Rec.2100 (PQ) */
	case 4: /* Rec.2100 (HLG) */
		if ((format == "P010") || (format == "P216") || (format == "P416")) {
			advancedUi->advancedMsg2->clear();
			advancedUi->advancedMsg2->setVisible(false);
		} else if (format == "I010") {
			advancedUi->advancedMsg2->setText(QTStr("Basic.Settings.Advanced.FormatWarning"));
			advancedUi->advancedMsg2->setVisible(true);
		} else {
			advancedUi->advancedMsg2->setText(QTStr("Basic.Settings.Advanced.FormatWarning2100"));
			advancedUi->advancedMsg2->setVisible(true);
		}
		break;
	default:
		if (format == "NV12") {
			advancedUi->advancedMsg2->clear();
			advancedUi->advancedMsg2->setVisible(false);
		} else if ((format == "I010") || (format == "P010") || (format == "P216") || (format == "P416")) {
			advancedUi->advancedMsg2->setText(QTStr("Basic.Settings.Advanced.FormatWarningPreciseSdr"));
			advancedUi->advancedMsg2->setVisible(true);
		} else {
			advancedUi->advancedMsg2->setText(QTStr("Basic.Settings.Advanced.FormatWarning"));
			advancedUi->advancedMsg2->setVisible(true);
		}
	}
}

void OBSBasicSettings::LoadAdvancedSettings()
{
	const char *videoColorFormat = config_get_string(main->Config(), "Video", "ColorFormat");
	const char *videoColorSpace = config_get_string(main->Config(), "Video", "ColorSpace");
	const char *videoColorRange = config_get_string(main->Config(), "Video", "ColorRange");
	int sdrWhiteLevel = static_cast<int>(config_get_uint(main->Config(), "Video", "SdrWhiteLevel"));
	int hdrNominalPeakLevel = static_cast<int>(config_get_uint(main->Config(), "Video", "HdrNominalPeakLevel"));

	bool enableDelay = config_get_bool(main->Config(), "Output", "DelayEnable");
	int delaySec = static_cast<int>(config_get_int(main->Config(), "Output", "DelaySec"));
	bool preserveDelay = config_get_bool(main->Config(), "Output", "DelayPreserve");
	bool reconnect = config_get_bool(main->Config(), "Output", "Reconnect");
	int retryDelay = static_cast<int>(config_get_int(main->Config(), "Output", "RetryDelay"));
	int maxRetries = static_cast<int>(config_get_int(main->Config(), "Output", "MaxRetries"));
	const char *filename = config_get_string(main->Config(), "Output", "FilenameFormatting");
	bool overwriteIfExists = config_get_bool(main->Config(), "Output", "OverwriteIfExists");
	const char *bindIP = config_get_string(main->Config(), "Output", "BindIP");
	const char *rbPrefix = config_get_string(main->Config(), "SimpleOutput", "RecRBPrefix");
	const char *rbSuffix = config_get_string(main->Config(), "SimpleOutput", "RecRBSuffix");
	bool autoRemux = config_get_bool(main->Config(), "Video", "AutoRemux");
	const char *hotkeyFocusType = config_get_string(App()->GetUserConfig(), "General", "HotkeyFocusType");
	bool dynBitrate = config_get_bool(main->Config(), "Output", "DynamicBitrate");
	const char *ipFamily = config_get_string(main->Config(), "Output", "IPFamily");
	bool confirmOnExit = config_get_bool(App()->GetUserConfig(), "General", "ConfirmOnExit");

	loading = true;

	LoadRendererList();

	advancedUi->confirmOnExit->setChecked(confirmOnExit);

	advancedUi->filenameFormatting->setText(filename);
	advancedUi->overwriteIfExists->setChecked(overwriteIfExists);
	advancedUi->simpleRBPrefix->setText(rbPrefix);
	advancedUi->simpleRBSuffix->setText(rbSuffix);

	advancedUi->reconnectEnable->setChecked(reconnect);
	advancedUi->reconnectRetryDelay->setValue(retryDelay);
	advancedUi->reconnectMaxRetries->setValue(maxRetries);

	advancedUi->streamDelaySec->setValue(delaySec);
	advancedUi->streamDelayPreserve->setChecked(preserveDelay);
	advancedUi->streamDelayEnable->setChecked(enableDelay);
	advancedUi->autoRemux->setChecked(autoRemux);
	advancedUi->dynBitrate->setChecked(dynBitrate);

	SetComboByValue(advancedUi->colorFormat, videoColorFormat);
	SetComboByValue(advancedUi->colorSpace, videoColorSpace);
	SetComboByValue(advancedUi->colorRange, videoColorRange);
	advancedUi->sdrWhiteLevel->setValue(sdrWhiteLevel);
	advancedUi->hdrNominalPeakLevel->setValue(hdrNominalPeakLevel);

	SetComboByValue(advancedUi->ipFamily, ipFamily);
	if (!SetComboByValue(advancedUi->bindToIP, bindIP)) {
		SetInvalidValue(advancedUi->bindToIP, bindIP, bindIP);
	}

	if (obs_video_active()) {
		advancedUi->advancedVideoContainer->setEnabled(false);
		advancedUi->advNetworkGroupBox->setEnabled(false);
	}

#ifdef OBS_SETTINGS_MACOS_VSYNC
	bool disableOSXVSync = config_get_bool(App()->GetAppConfig(), "Video", "DisableOSXVSync");
	bool resetOSXVSync = config_get_bool(App()->GetAppConfig(), "Video", "ResetOSXVSyncOnExit");
	advancedUi->disableOSXVSync->setChecked(disableOSXVSync);
	advancedUi->resetOSXVSync->setChecked(resetOSXVSync);
	advancedUi->resetOSXVSync->setEnabled(disableOSXVSync);
#endif
#ifdef OBS_SETTINGS_WINDOWS
	const char *processPriority = config_get_string(App()->GetAppConfig(), "General", "ProcessPriority");
	bool enableNewSocketLoop = config_get_bool(main->Config(), "Output", "NewSocketLoopEnable");
	bool enableLowLatencyMode = config_get_bool(main->Config(), "Output", "LowLatencyEnable");

	int idx = advancedUi->processPriority->findData(processPriority);
	if (idx == -1) {
		idx = advancedUi->processPriority->findData("Normal");
	}
	advancedUi->processPriority->setCurrentIndex(idx);

	advancedUi->enableNewSocketLoop->setChecked(enableNewSocketLoop);
	advancedUi->enableLowLatencyMode->setChecked(enableLowLatencyMode);
	advancedUi->enableLowLatencyMode->setToolTip(QTStr("Basic.Settings.Advanced.Network.TCPPacing.Tooltip"));
#endif
#ifdef OBS_SETTINGS_BROWSER_HWACCEL
	bool browserHWAccel = config_get_bool(App()->GetAppConfig(), "General", "BrowserHWAccel");
	advancedUi->browserHWAccel->setChecked(browserHWAccel);
	prevBrowserAccel = advancedUi->browserHWAccel->isChecked();
#endif

	SetComboByValue(advancedUi->hotkeyFocusType, hotkeyFocusType);

	loading = false;
}

template<typename Func>
static inline void LayoutHotkey(OBSBasicSettings *settings, obs_hotkey_id id, obs_hotkey_t *key, Func &&fun,
				const map<obs_hotkey_id, vector<obs_key_combination_t>> &keys)
{
	auto *label = new OBSHotkeyLabel;
	QString text = QT_UTF8(obs_hotkey_get_description(key));

	label->setProperty("fullName", text);
	TruncateLabel(label, text);

	OBSHotkeyWidget *hw = nullptr;

	auto combos = keys.find(id);
	if (combos == std::end(keys)) {
		hw = new OBSHotkeyWidget(settings, id, obs_hotkey_get_name(key), settings);
	} else {
		hw = new OBSHotkeyWidget(settings, id, obs_hotkey_get_name(key), settings, combos->second);
	}

	hw->label = label;
	hw->setAccessibleName(text);
	label->widget = hw;

	fun(key, label, hw);
}

template<typename Func, typename T> static QLabel *makeLabel(T &t, Func &&getName)
{
	QLabel *label = new QLabel(getName(t));
	label->setStyleSheet("font-weight: bold;");
	return label;
}

template<typename Func> static QLabel *makeLabel(const OBSSource &source, Func &&)
{
	OBSSourceLabel *label = new OBSSourceLabel(source);
	label->setStyleSheet("font-weight: bold;");
	QString name = QT_UTF8(obs_source_get_name(source));
	TruncateLabel(label, name);

	return label;
}

template<typename Func, typename T>
static inline void AddHotkeys(QFormLayout &layout, Func &&getName,
			      std::vector<std::tuple<T, QPointer<QLabel>, QPointer<QWidget>>> &hotkeys)
{
	if (hotkeys.empty()) {
		return;
	}

	layout.setItem(layout.rowCount(), QFormLayout::SpanningRole, new QSpacerItem(0, 10));

	using tuple_type = std::tuple<T, QPointer<QLabel>, QPointer<QWidget>>;

	stable_sort(begin(hotkeys), end(hotkeys), [&](const tuple_type &a, const tuple_type &b) {
		const auto &o_a = get<0>(a);
		const auto &o_b = get<0>(b);
		return o_a != o_b && string(getName(o_a)) < getName(o_b);
	});

	string prevName;
	for (const auto &hotkey : hotkeys) {
		const auto &o = get<0>(hotkey);
		const char *name = getName(o);
		if (prevName != name) {
			prevName = name;
			layout.setItem(layout.rowCount(), QFormLayout::SpanningRole, new QSpacerItem(0, 10));
			layout.addRow(makeLabel(o, getName));
		}

		auto hlabel = get<1>(hotkey);
		auto widget = get<2>(hotkey);
		layout.addRow(hlabel, widget);
	}
}

/* Background hotkeys through the desktop (Wayland): a status banner above
 * the hotkeys and a marker after each key field. */
void OBSBasicSettings::LoadHotkeyBackgroundBanner()
{
	if (hotkeyBackgroundBanner) {
		hotkeyBackgroundBanner->Refresh();
		return;
	}
	if (obs_hotkeys_get_background_state(nullptr) == OBS_HOTKEYS_BACKGROUND_NATIVE) {
		return;
	}

	auto combos = [this]() {
		std::vector<obs_key_combination_t> combos;
		for (auto &hotkey : hotkeys) {
			if (!hotkey.second) {
				continue;
			}
			for (auto &edit : hotkey.second->edits) {
				if (edit) {
					combos.push_back(edit->key);
				}
			}
		}
		return combos;
	};
	auto offBySetting = [this]() {
		return CurrentHotkeyFocusType() == "DisableHotkeysOutOfFocus";
	};

	hotkeyBackgroundBanner = new OBSHotkeyBackgroundBanner(ui->hotkeyPage, combos, offBySetting);
	connect(hotkeyBackgroundBanner, &OBSHotkeyBackgroundBanner::Refreshed, this,
		&OBSBasicSettings::UpdateHotkeyBackgroundMarkers);
	static_cast<QBoxLayout *>(ui->hotkeyPage->layout())->insertWidget(0, hotkeyBackgroundBanner);
	hotkeyBackgroundBanner->Refresh();
}

void OBSBasicSettings::UpdateHotkeyBackgroundMarkers()
{
	if (!hotkeyBackgroundBanner) {
		return;
	}

	const HotkeyBackground::Input &input = hotkeyBackgroundBanner->CurrentInput();
	bool shown = hotkeyBackgroundBanner->isVisibleTo(ui->hotkeyPage);

	/* One column wide enough for any marker, on every row, so the key
	 * fields keep their width and stay aligned. */
	int width = 0;
	QFontMetrics metrics(hotkeyBackgroundBanner->font());
	for (auto marker : {HotkeyBackground::Marker::Background, HotkeyBackground::Marker::FocusOnly,
			    HotkeyBackground::Marker::NotInConfig, HotkeyBackground::Marker::Pending,
			    HotkeyBackground::Marker::NotBound, HotkeyBackground::Marker::OtherKey}) {
		width = std::max(width, metrics.horizontalAdvance(OBSHotkeyBackgroundBanner::MarkerText(marker)));
	}
	width += metrics.averageCharWidth() * 2;

	auto update = [input, shown, width](obs_key_combination_t combo, QLabel *label) {
		HotkeyBackground::Marker marker = HotkeyBackground::MarkerFor(input, combo);
		label->setVisible(shown && input.state != OBS_HOTKEYS_BACKGROUND_NATIVE);
		label->setFixedWidth(width);
		/* The desktop has a different key that reads exactly: the marker
		 * becomes a link that puts that key in this row. */
		auto desktopCombo = HotkeyBackground::DesktopCombo(input, combo);
		QString text = OBSHotkeyBackgroundBanner::MarkerText(marker);
		label->setProperty("desktopKey", desktopCombo ? int(desktopCombo->key) : -1);
		label->setProperty("desktopModifiers", desktopCombo ? int(desktopCombo->modifiers) : 0);
		label->setTextFormat(desktopCombo ? Qt::RichText : Qt::PlainText);
		label->setText(desktopCombo ? QString("<a href=\"use\">%1</a>").arg(text.toHtmlEscaped()) : text);
		/* ▲ markers need the user: the theme's warning color. */
		const char *cls = OBSHotkeyBackgroundBanner::MarkerNeedsUser(marker) ? "text-warning" : "text-muted";
		if (label->property("class").toString() != cls) {
			label->setProperty("class", cls);
			label->style()->unpolish(label);
			label->style()->polish(label);
		}
		std::string trigger = HotkeyBackground::DesktopTrigger(input, combo);
		QString toolTip = OBSHotkeyBackgroundBanner::MarkerToolTip(marker, input, trigger);
		if (desktopCombo) {
			toolTip += "\n" + QTStr("Basic.Settings.Hotkeys.Background.Marker.UseKey")
						  .arg(QString::fromStdString(trigger));
		}
		label->setToolTip(toolTip);
	};
	for (auto &hotkey : hotkeys) {
		if (hotkey.second) {
			hotkey.second->SetBackgroundMarkers(update);
		}
	}
}

void OBSBasicSettings::LoadHotkeySettings(obs_hotkey_id ignoreKey)
{
	hotkeys.clear();
	if (ui->hotkeyFormLayout->rowCount() > 0) {
		QLayoutItem *forDeletion = ui->hotkeyFormLayout->takeAt(0);
		forDeletion->widget()->deleteLater();
		delete forDeletion;
	}
	ui->hotkeyFilterSearch->blockSignals(true);
	ui->hotkeyFilterInput->blockSignals(true);
	ui->hotkeyFilterSearch->setText("");
	ui->hotkeyFilterInput->ResetKey();
	ui->hotkeyFilterSearch->blockSignals(false);
	ui->hotkeyFilterInput->blockSignals(false);

	using keys_t = map<obs_hotkey_id, vector<obs_key_combination_t>>;
	keys_t keys;
	obs_enum_hotkey_bindings(
		[](void *handler_data, size_t, obs_hotkey_binding_t *binding) {
			auto &keys = *static_cast<keys_t *>(handler_data);

			keys[obs_hotkey_binding_get_hotkey_id(binding)].emplace_back(
				obs_hotkey_binding_get_key_combination(binding));

			return true;
		},
		&keys);

	QFormLayout *hotkeysLayout = new QFormLayout();
	hotkeysLayout->setVerticalSpacing(0);
	hotkeysLayout->setFieldGrowthPolicy(QFormLayout::AllNonFixedFieldsGrow);
	hotkeysLayout->setLabelAlignment(Qt::AlignRight | Qt::AlignTrailing | Qt::AlignVCenter);
	auto hotkeyChildWidget = new QWidget();
	hotkeyChildWidget->setLayout(hotkeysLayout);
	ui->hotkeyFormLayout->addRow(hotkeyChildWidget);

	using namespace std;
	using encoders_elem_t = tuple<OBSEncoder, QPointer<QLabel>, QPointer<QWidget>>;
	using outputs_elem_t = tuple<OBSOutput, QPointer<QLabel>, QPointer<QWidget>>;
	using services_elem_t = tuple<OBSService, QPointer<QLabel>, QPointer<QWidget>>;
	using sources_elem_t = tuple<OBSSource, QPointer<QLabel>, QPointer<QWidget>>;
	vector<encoders_elem_t> encoders;
	vector<outputs_elem_t> outputs;
	vector<services_elem_t> services;
	vector<sources_elem_t> scenes;
	vector<sources_elem_t> sources;

	vector<obs_hotkey_id> pairIds;
	map<obs_hotkey_id, pair<obs_hotkey_id, OBSHotkeyLabel *>> pairLabels;

	using std::move;

	auto HandleEncoder = [&](void *registerer, OBSHotkeyLabel *label, OBSHotkeyWidget *hw) {
		auto weak_encoder = static_cast<obs_weak_encoder_t *>(registerer);
		auto encoder = OBSGetStrongRef(weak_encoder);

		if (!encoder) {
			return true;
		}

		encoders.emplace_back(std::move(encoder), label, hw);
		return false;
	};

	auto HandleOutput = [&](void *registerer, OBSHotkeyLabel *label, OBSHotkeyWidget *hw) {
		auto weak_output = static_cast<obs_weak_output_t *>(registerer);
		auto output = OBSGetStrongRef(weak_output);

		if (!output) {
			return true;
		}

		outputs.emplace_back(std::move(output), label, hw);
		return false;
	};

	auto HandleService = [&](void *registerer, OBSHotkeyLabel *label, OBSHotkeyWidget *hw) {
		auto weak_service = static_cast<obs_weak_service_t *>(registerer);
		auto service = OBSGetStrongRef(weak_service);

		if (!service) {
			return true;
		}

		services.emplace_back(std::move(service), label, hw);
		return false;
	};

	auto HandleSource = [&](void *registerer, OBSHotkeyLabel *label, OBSHotkeyWidget *hw) {
		auto weak_source = static_cast<obs_weak_source_t *>(registerer);
		auto source = OBSGetStrongRef(weak_source);

		if (!source) {
			return true;
		}

		if (obs_scene_from_source(source)) {
			scenes.emplace_back(source, label, hw);
		} else if (obs_source_get_name(source) != NULL) {
			sources.emplace_back(source, label, hw);
		}

		return false;
	};

	auto RegisterHotkey = [&](obs_hotkey_t *key, OBSHotkeyLabel *label, OBSHotkeyWidget *hw) {
		auto registerer_type = obs_hotkey_get_registerer_type(key);
		void *registerer = obs_hotkey_get_registerer(key);

		obs_hotkey_id partner = obs_hotkey_get_pair_partner_id(key);
		if (partner != OBS_INVALID_HOTKEY_ID) {
			pairLabels.emplace(obs_hotkey_get_id(key), make_pair(partner, label));
			pairIds.push_back(obs_hotkey_get_id(key));
		}

		using std::move;

		switch (registerer_type) {
		case OBS_HOTKEY_REGISTERER_FRONTEND:
			hotkeysLayout->addRow(label, hw);
			break;

		case OBS_HOTKEY_REGISTERER_ENCODER:
			if (HandleEncoder(registerer, label, hw)) {
				return;
			}
			break;

		case OBS_HOTKEY_REGISTERER_OUTPUT:
			if (HandleOutput(registerer, label, hw)) {
				return;
			}
			break;

		case OBS_HOTKEY_REGISTERER_SERVICE:
			if (HandleService(registerer, label, hw)) {
				return;
			}
			break;

		case OBS_HOTKEY_REGISTERER_SOURCE:
			if (HandleSource(registerer, label, hw)) {
				return;
			}
			break;
		}

		hotkeys.emplace_back(registerer_type == OBS_HOTKEY_REGISTERER_FRONTEND, hw);
		connect(hw, &OBSHotkeyWidget::KeyChanged, this, [this, hotkeysLayout]() {
			HotkeysChanged();
			ScanDuplicateHotkeys(hotkeysLayout);
			if (hotkeyBackgroundBanner) {
				hotkeyBackgroundBanner->Refresh();
			}
		});
		connect(hw, &OBSHotkeyWidget::SearchKey, this, [this](obs_key_combination_t combo) {
			ui->hotkeyFilterSearch->setText("");
			ui->hotkeyFilterInput->HandleNewKey(combo);
			ui->hotkeyFilterInput->KeyChanged(combo);
		});
	};

	auto hotkey_enum_data = make_tuple(RegisterHotkey, std::move(keys), ignoreKey, this);
	using data_t = decltype(hotkey_enum_data);
	obs_enum_hotkeys(
		[](void *handler_data, obs_hotkey_id id, obs_hotkey_t *key) {
			data_t &d = *static_cast<data_t *>(handler_data);
			if (id != get<2>(d)) {
				LayoutHotkey(get<3>(d), id, key, get<0>(d), get<1>(d));
			}
			return true;
		},
		&hotkey_enum_data);

	for (auto keyId : pairIds) {
		auto data1 = pairLabels.find(keyId);
		if (data1 == end(pairLabels)) {
			continue;
		}

		auto &label1 = data1->second.second;
		if (label1->pairPartner) {
			continue;
		}

		auto data2 = pairLabels.find(data1->second.first);
		if (data2 == end(pairLabels)) {
			continue;
		}

		auto &label2 = data2->second.second;
		if (label2->pairPartner) {
			continue;
		}

		QString tt = QTStr("Basic.Settings.Hotkeys.Pair");
		auto name1 = label1->text();
		auto name2 = label2->text();

		auto Update = [&](OBSHotkeyLabel *label, const QString &name, OBSHotkeyLabel *other,
				  const QString &otherName) {
			QString string = other->property("fullName").value<QString>();

			if (string.isEmpty() || string.isNull()) {
				string = otherName;
			}

			label->setToolTip(tt.arg(string));
			label->setText(name + " *");
			label->pairPartner = other;
		};
		Update(label1, name1, label2, name2);
		Update(label2, name2, label1, name1);
	}

	AddHotkeys(*hotkeysLayout, obs_output_get_name, outputs);
	AddHotkeys(*hotkeysLayout, obs_source_get_name, scenes);
	AddHotkeys(*hotkeysLayout, obs_source_get_name, sources);
	AddHotkeys(*hotkeysLayout, obs_encoder_get_name, encoders);
	AddHotkeys(*hotkeysLayout, obs_service_get_name, services);

	ScanDuplicateHotkeys(hotkeysLayout);
	LoadHotkeyBackgroundBanner();

	/* After this function returns the UI can still be unresponsive for a bit.
	 * So by deferring the call to unsetCursor() to the Qt event loop it will
	 * take until it has actually finished processing the created widgets
	 * before the cursor is reset. */
	QTimer::singleShot(1, this, &OBSBasicSettings::unsetCursor);
	hotkeysLoaded = true;
	tabInitState.MarkInitialized(SettingsTabPolicy::Tab::Hotkeys);
}

QString OBSBasicSettings::CurrentProtocol() const
{
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream)) {
		return protocol;
	}
	obs_service_t *service_obj = main->GetService();
	const char *proto = service_obj ? obs_service_get_protocol(service_obj) : nullptr;
	return (proto && *proto) ? QT_UTF8(proto) : QStringLiteral("RTMP");
}

bool OBSBasicSettings::CurrentIsCustomService() const
{
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream)) {
		return IsCustomService();
	}
	obs_service_t *service_obj = main->GetService();
	const char *type = service_obj ? obs_service_get_type(service_obj) : nullptr;
	return type && strcmp(type, "rtmp_custom") == 0;
}

QString OBSBasicSettings::CurrentServiceName() const
{
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream)) {
		return streamUi->service->currentText();
	}
	obs_service_t *service_obj = main->GetService();
	if (!service_obj) {
		return {};
	}
	OBSDataAutoRelease settings = obs_service_get_settings(service_obj);
	const char *service = settings ? obs_data_get_string(settings, "service") : nullptr;
	return service ? QT_UTF8(service) : QString();
}

bool OBSBasicSettings::CurrentIgnoreRecommended() const
{
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream)) {
		return streamUi->ignoreRecommended->isChecked();
	}
	return config_get_bool(main->Config(), "Stream1", "IgnoreRecommended");
}

bool OBSBasicSettings::CurrentIsSimpleOutputMode() const
{
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		return outputUi->outputMode->currentIndex() == 0;
	}
	const char *mode = config_get_string(main->Config(), "Output", "Mode");
	return astrcmpi(mode, "Advanced") != 0;
}

QString OBSBasicSettings::CurrentHotkeyFocusType() const
{
	if (advancedUi) {
		return GetComboData(advancedUi->hotkeyFocusType);
	}
	return config_get_string(App()->GetUserConfig(), "General", "HotkeyFocusType");
}

QString OBSBasicSettings::CurrentSpeakerLayout() const
{
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Audio)) {
		return audioUi->channelSetup->currentText();
	}
	const char *speakers = config_get_string(main->Config(), "Audio", "ChannelSetup");
	return speakers ? QT_UTF8(speakers) : QString();
}

void OBSBasicSettings::InitOutputPage()
{
	BuildOutputPage();

	LoadFormats();
	FillSimpleRecordingValues();
	LoadOutputSettings();
	loading = true;

	uint32_t out_cx = outputCX;
	uint32_t out_cy = outputCY;
	if (!out_cx || !out_cy) {
		out_cx = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "OutputCX"));
		out_cy = static_cast<uint32_t>(config_get_uint(main->Config(), "Video", "OutputCY"));
	}
	PopulateAdvOutputRescaleLists(out_cx, out_cy);

	UpdateVodTrackSetting();
	SimpleRecordingQualityChanged();
	AdvOutSplitFileChanged();
	AdvOutRecCheckCodecs();
	AdvOutRecCheckWarnings();
	UpdateAutomaticReplayBufferCheckboxes();
}

void OBSBasicSettings::InitAudioPage()
{
	BuildAudioPage();

	if (obs_audio_monitoring_available()) {
		FillAudioMonitoringDevices();
	}

	LoadAudioSettings();
	loading = true;
	channelIndex = audioUi->channelSetup->currentIndex();
	sampleRateIndex = audioUi->sampleRate->currentIndex();
	llBufferingEnabled = audioUi->lowLatencyBuffering->isChecked();
	UpdateAudioWarnings();
}

void OBSBasicSettings::InitVideoPage()
{
	LoadVideoSettings();
	loading = true;

	if (!CurrentIsCustomService() && !CurrentIgnoreRecommended()) {
		OBSService service = GetStream1Service();
		if (service) {
			BPtr<obs_service_resolution> res_list;
			size_t res_count = 0;
			int max_fps = 0;
			obs_service_get_supported_resolutions(service, &res_list, &res_count);
			obs_service_get_max_fps(service, &max_fps);
			if (res_count > 0 || max_fps > 0) {
				QMetaObject::invokeMethod(this, &OBSBasicSettings::UpdateResFPSLimits,
							  Qt::QueuedConnection);
			}
		}
	}
}

/* The text depends on the recording format of the selected output mode: the one
 * on the Output page, or the saved one before that page was opened. */
void OBSBasicSettings::UpdateAutoRemuxText()
{
	if (!advancedUi) {
		return;
	}

	const bool simple = CurrentIsSimpleOutputMode();
	QString format;
	QString quality;
	if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		format = GetComboData(simple ? outputUi->simpleOutRecFormat : outputUi->advOutRecFormat);
		quality = GetComboData(outputUi->simpleOutRecQuality);
	} else {
		format = config_get_string(main->Config(), simple ? "SimpleOutput" : "AdvOut", "RecFormat2");
		quality = config_get_string(main->Config(), "SimpleOutput", "RecQuality");
	}

	QString text = QTStr("Basic.Settings.Advanced.AutoRemux").arg("mp4");
	if ((format == "mp4" || format == "mov") && !(simple && quality == "Lossless")) {
		text += " " + QTStr("Basic.Settings.Advanced.AutoRemux.MP4");
	}
	advancedUi->autoRemux->setText(text);
}

void OBSBasicSettings::InitAdvancedPage()
{
	BuildAdvancedPage();

	LoadColorRanges();
	LoadColorSpaces();
	LoadColorFormats();

	// Get Bind to IP Addresses
	OBSProperties ppts = obs_get_output_properties("rtmp_output");
	obs_property_t *p = obs_properties_get(ppts, "bind_ip");

	size_t count = obs_property_list_item_count(p);
	for (size_t i = 0; i < count; i++) {
		const char *name = obs_property_list_item_name(p, i);
		const char *val = obs_property_list_item_string(p, i);

		advancedUi->bindToIP->addItem(QT_UTF8(name), val);
	}

	// Add IP Family options
	p = obs_properties_get(ppts, "ip_family");

	count = obs_property_list_item_count(p);
	for (size_t i = 0; i < count; i++) {
		const char *name = obs_property_list_item_name(p, i);
		const char *val = obs_property_list_item_string(p, i);

		advancedUi->ipFamily->addItem(QT_UTF8(name), val);
	}

	QStringList specList = QTStr("FilenameFormatting.completer").split(QRegularExpression("\n"));
	QCompleter *specCompleter = new QCompleter(specList);
	specCompleter->setCaseSensitivity(Qt::CaseSensitive);
	specCompleter->setFilterMode(Qt::MatchContains);
	delete advancedUi->filenameFormatting->completer();
	advancedUi->filenameFormatting->setCompleter(specCompleter);
	advancedUi->filenameFormatting->setToolTip(makeFormatToolTip());

	LoadAdvancedSettings();
	loading = true;

	UpdateAutoRemuxText();

	UpdateAdvNetworkGroup();
	UpdateStreamDelayEstimate();
}

void OBSBasicSettings::EnsurePageInitialized(int page)
{
	static_assert(static_cast<size_t>(Pages::NUM_PAGES) == SettingsTabPolicy::kTabCount,
		      "SettingsTabPolicy::Tab must stay aligned with OBSBasicSettings::Pages");

	if (page < 0 || page >= Pages::NUM_PAGES) {
		return;
	}

	const auto tab = static_cast<SettingsTabPolicy::Tab>(page);
	if (!tabInitState.TryBeginInit(tab)) {
		return;
	}

	SettingsTabPolicy::ScopedLoading loadingGuard(loading);

	switch (page) {
	case Pages::GENERAL:
		LoadGeneralSettings();
		break;
	case Pages::APPEARANCE:
		InitAppearancePage();
		LoadAppearanceSettings();
		break;
	case Pages::STREAM:
		InitStreamPage();
		LoadStream1Settings();
		if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Advanced)) {
			UpdateAdvNetworkGroup();
		}
		break;
	case Pages::OUTPUT:
		InitOutputPage();
		break;
	case Pages::AUDIO:
		InitAudioPage();
		break;
	case Pages::VIDEO:
		InitVideoPage();
		break;
	case Pages::HOTKEYS:
		LoadHotkeySettings();
		break;
	case Pages::ACCESSIBILITY:
		LoadA11ySettings();
		break;
	case Pages::ADVANCED:
		InitAdvancedPage();
		break;
	default:
		break;
	}
}

void OBSBasicSettings::SetPage(int page)
{
	if (page < 0 || page >= Pages::NUM_PAGES) {
		return;
	}

	EnsurePageInitialized(page);

	if (ui->listWidget->currentRow() != page) {
		ui->listWidget->setCurrentRow(page);
	}
	if (ui->settingsPages->currentIndex() != page) {
		ui->settingsPages->setCurrentIndex(page);
	}

	pageIndex = page;
}

void OBSBasicSettings::LoadSettings(bool changedOnly)
{
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::General, changedOnly, generalChanged)) {
		LoadGeneralSettings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Stream, changedOnly, stream1Changed)) {
		LoadStream1Settings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Output, changedOnly, outputsChanged)) {
		LoadOutputSettings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Audio, changedOnly, audioChanged)) {
		LoadAudioSettings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Video, changedOnly, videoChanged)) {
		LoadVideoSettings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Accessibility, changedOnly, a11yChanged)) {
		LoadA11ySettings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Appearance, changedOnly, appearanceChanged)) {
		LoadAppearanceSettings();
	}
	if (tabInitState.ShouldReload(SettingsTabPolicy::Tab::Advanced, changedOnly, advancedChanged)) {
		LoadAdvancedSettings();
	}
}

void OBSBasicSettings::SaveGeneralSettings()
{
	int languageIndex = ui->language->currentIndex();
	QVariant langData = ui->language->itemData(languageIndex);
	string language = langData.toString().toStdString();

	if (WidgetChanged(ui->language)) {
		config_set_string(App()->GetUserConfig(), "General", "Language", language.c_str());
	}

#ifdef OBS_PLATFORM_HAS_UPDATE_BRANCHES
	if (WidgetChanged(ui->enableAutoUpdates)) {
		config_set_bool(App()->GetAppConfig(), "General", "EnableAutoUpdates",
				ui->enableAutoUpdates->isChecked());
	}
	int branchIdx = ui->updateChannelBox->currentIndex();
	QString branchName = ui->updateChannelBox->itemData(branchIdx).toString();

	if (WidgetChanged(ui->updateChannelBox)) {
		config_set_string(App()->GetAppConfig(), "General", "UpdateBranch", QT_TO_UTF8(branchName));
		forceUpdateCheck = true;
	}
#endif
#ifdef OBS_SETTINGS_WINDOWS
	if (ui->hideOBSFromCapture && WidgetChanged(ui->hideOBSFromCapture)) {
		bool hide_window = ui->hideOBSFromCapture->isChecked();
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "HideOBSWindowsFromCapture", hide_window);

		QWindowList windows = QGuiApplication::allWindows();
		for (auto window : windows) {
			if (window->isVisible()) {
				main->SetDisplayAffinity(window);
			}
		}

		blog(LOG_INFO, "Hide OBS windows from screen capture: %s", hide_window ? "true" : "false");
	}
#endif
	if (WidgetChanged(ui->openStatsOnStartup)) {
		config_set_bool(main->Config(), "General", "OpenStatsOnStartup", ui->openStatsOnStartup->isChecked());
	}
	if (WidgetChanged(ui->snappingEnabled)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SnappingEnabled",
				ui->snappingEnabled->isChecked());
	}
	if (WidgetChanged(ui->screenSnapping)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "ScreenSnapping",
				ui->screenSnapping->isChecked());
	}
	if (WidgetChanged(ui->centerSnapping)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "CenterSnapping",
				ui->centerSnapping->isChecked());
	}
	if (WidgetChanged(ui->sourceSnapping)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SourceSnapping",
				ui->sourceSnapping->isChecked());
	}
	if (WidgetChanged(ui->snapDistance)) {
		config_set_double(App()->GetUserConfig(), "BasicWindow", "SnapDistance", ui->snapDistance->value());
	}
	if (WidgetChanged(ui->overflowAlwaysVisible) || WidgetChanged(ui->overflowHide) ||
	    WidgetChanged(ui->overflowSelectionHide)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "OverflowAlwaysVisible",
				ui->overflowAlwaysVisible->isChecked());
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "OverflowHidden", ui->overflowHide->isChecked());
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "OverflowSelectionHidden",
				ui->overflowSelectionHide->isChecked());
		main->UpdatePreviewOverflowSettings();
	}
	if (WidgetChanged(ui->previewSafeAreas)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "ShowSafeAreas",
				ui->previewSafeAreas->isChecked());
		main->UpdatePreviewSafeAreas();
	}

	if (WidgetChanged(ui->previewSpacingHelpers)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SpacingHelpersEnabled",
				ui->previewSpacingHelpers->isChecked());
		main->UpdatePreviewSpacingHelpers();
	}

	if (WidgetChanged(ui->doubleClickSwitch)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "TransitionOnDoubleClick",
				ui->doubleClickSwitch->isChecked());
	}
	if (WidgetChanged(ui->automaticSearch)) {
		config_set_bool(App()->GetUserConfig(), "General", "AutomaticCollectionSearch",
				ui->automaticSearch->isChecked());
	}

	config_set_bool(App()->GetUserConfig(), "BasicWindow", "WarnBeforeStartingStream",
			ui->warnBeforeStreamStart->isChecked());
	config_set_bool(App()->GetUserConfig(), "BasicWindow", "WarnBeforeStoppingStream",
			ui->warnBeforeStreamStop->isChecked());
	config_set_bool(App()->GetUserConfig(), "BasicWindow", "WarnBeforeStoppingRecord",
			ui->warnBeforeRecordStop->isChecked());

	if (WidgetChanged(ui->hideProjectorCursor)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "HideProjectorCursor",
				ui->hideProjectorCursor->isChecked());
		main->UpdateProjectorHideCursor();
	}

	if (WidgetChanged(ui->projectorAlwaysOnTop)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "ProjectorAlwaysOnTop",
				ui->projectorAlwaysOnTop->isChecked());
#ifdef OBS_SETTINGS_PROJECTOR_ON_TOP
		main->UpdateProjectorAlwaysOnTop(ui->projectorAlwaysOnTop->isChecked());
#else
		main->ResetProjectors();
#endif
	}

	if (WidgetChanged(ui->recordWhenStreaming)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "RecordWhenStreaming",
				ui->recordWhenStreaming->isChecked());
	}
	if (WidgetChanged(ui->keepRecordStreamStops)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "KeepRecordingWhenStreamStops",
				ui->keepRecordStreamStops->isChecked());
	}

	if (WidgetChanged(ui->replayWhileStreaming)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "ReplayBufferWhileStreaming",
				ui->replayWhileStreaming->isChecked());
	}
	if (WidgetChanged(ui->keepReplayStreamStops)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "KeepReplayBufferStreamStops",
				ui->keepReplayStreamStops->isChecked());
	}

	if (WidgetChanged(ui->systemTrayEnabled)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayEnabled",
				ui->systemTrayEnabled->isChecked());

		main->SystemTray(false);
	}

	if (WidgetChanged(ui->systemTrayWhenStarted)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayWhenStarted",
				ui->systemTrayWhenStarted->isChecked());
	}

	if (WidgetChanged(ui->systemTrayAlways)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SysTrayMinimizeToTray",
				ui->systemTrayAlways->isChecked());
	}

	if (WidgetChanged(ui->saveProjectors)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "SaveProjectors",
				ui->saveProjectors->isChecked());
	}

	if (WidgetChanged(ui->closeProjectors)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "CloseExistingProjectors",
				ui->closeProjectors->isChecked());
	}

	if (WidgetChanged(ui->studioPortraitLayout)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "StudioPortraitLayout",
				ui->studioPortraitLayout->isChecked());

		main->ResetUI();
	}

	if (WidgetChanged(ui->prevProgLabelToggle)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "StudioModeLabels",
				ui->prevProgLabelToggle->isChecked());

		main->ResetUI();
	}

	bool multiviewChanged = false;
	if (WidgetChanged(ui->multiviewMouseSwitch)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "MultiviewMouseSwitch",
				ui->multiviewMouseSwitch->isChecked());
		multiviewChanged = true;
	}

	if (WidgetChanged(ui->multiviewDrawNames)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "MultiviewDrawNames",
				ui->multiviewDrawNames->isChecked());
		multiviewChanged = true;
	}

	if (WidgetChanged(ui->multiviewDrawAreas)) {
		config_set_bool(App()->GetUserConfig(), "BasicWindow", "MultiviewDrawAreas",
				ui->multiviewDrawAreas->isChecked());
		multiviewChanged = true;
	}

	if (WidgetChanged(ui->multiviewLayout)) {
		config_set_int(App()->GetUserConfig(), "BasicWindow", "MultiviewLayout",
			       ui->multiviewLayout->currentData().toInt());
		multiviewChanged = true;
	}

	if (multiviewChanged) {
		OBSProjector::UpdateMultiviewProjectors();
	}
}

void OBSBasicSettings::SaveVideoSettings()
{
	QString baseResolution = ui->baseResolution->currentText();
	QString outputResolution = ui->outputResolution->currentText();
	int fpsType = ui->fpsType->currentIndex();
	uint32_t cx = 0, cy = 0;

	/* ------------------- */

	if (WidgetChanged(ui->baseResolution) && ConvertResText(QT_TO_UTF8(baseResolution), cx, cy)) {
		config_set_uint(main->Config(), "Video", "BaseCX", cx);
		config_set_uint(main->Config(), "Video", "BaseCY", cy);
	}

	if (WidgetChanged(ui->outputResolution) && ConvertResText(QT_TO_UTF8(outputResolution), cx, cy)) {
		config_set_uint(main->Config(), "Video", "OutputCX", cx);
		config_set_uint(main->Config(), "Video", "OutputCY", cy);
	}

	if (WidgetChanged(ui->fpsType)) {
		config_set_uint(main->Config(), "Video", "FPSType", static_cast<uint64_t>(fpsType));
	}

	SaveCombo(ui->fpsCommon, "Video", "FPSCommon");
	SaveSpinBox(ui->fpsInteger, "Video", "FPSInt");
	SaveSpinBox(ui->fpsNumerator, "Video", "FPSNum");
	SaveSpinBox(ui->fpsDenominator, "Video", "FPSDen");
	SaveComboData(ui->downscaleFilter, "Video", "ScaleType");
}

void OBSBasicSettings::SaveAdvancedSettings()
{
#ifdef OBS_SETTINGS_RENDERER
	if (WidgetChanged(advancedUi->renderer)) {
		config_set_string(App()->GetAppConfig(), "Video", "Renderer",
				  QT_TO_UTF8(advancedUi->renderer->currentData().toString()));
	}
#endif

#ifdef OBS_SETTINGS_WINDOWS
	std::string priority = advancedUi->processPriority->currentData().toString().toStdString();
	config_set_string(App()->GetAppConfig(), "General", "ProcessPriority", priority.c_str());
	if (main->Active()) {
		SetProcessPriority(priority.c_str());
	}

	SaveCheckBox(advancedUi->enableNewSocketLoop, "Output", "NewSocketLoopEnable");
	SaveCheckBox(advancedUi->enableLowLatencyMode, "Output", "LowLatencyEnable");
#endif
#ifdef OBS_SETTINGS_BROWSER_HWACCEL
	bool browserHWAccel = advancedUi->browserHWAccel->isChecked();
	config_set_bool(App()->GetAppConfig(), "General", "BrowserHWAccel", browserHWAccel);
#endif

	if (WidgetChanged(advancedUi->hotkeyFocusType)) {
		QString str = GetComboData(advancedUi->hotkeyFocusType);
		config_set_string(App()->GetUserConfig(), "General", "HotkeyFocusType", QT_TO_UTF8(str));
	}

#ifdef OBS_SETTINGS_MACOS_VSYNC
	if (WidgetChanged(advancedUi->disableOSXVSync)) {
		bool disable = advancedUi->disableOSXVSync->isChecked();
		config_set_bool(App()->GetAppConfig(), "Video", "DisableOSXVSync", disable);
		EnableOSXVSync(!disable);
	}
	if (WidgetChanged(advancedUi->resetOSXVSync)) {
		config_set_bool(App()->GetAppConfig(), "Video", "ResetOSXVSyncOnExit",
				advancedUi->resetOSXVSync->isChecked());
	}
#endif

	SaveComboData(advancedUi->colorFormat, "Video", "ColorFormat");
	SaveComboData(advancedUi->colorSpace, "Video", "ColorSpace");
	SaveComboData(advancedUi->colorRange, "Video", "ColorRange");
	SaveSpinBox(advancedUi->sdrWhiteLevel, "Video", "SdrWhiteLevel");
	SaveSpinBox(advancedUi->hdrNominalPeakLevel, "Video", "HdrNominalPeakLevel");

	if (WidgetChanged(advancedUi->confirmOnExit)) {
		config_set_bool(App()->GetUserConfig(), "General", "ConfirmOnExit",
				advancedUi->confirmOnExit->isChecked());
	}

	SaveEdit(advancedUi->filenameFormatting, "Output", "FilenameFormatting");
	SaveEdit(advancedUi->simpleRBPrefix, "SimpleOutput", "RecRBPrefix");
	SaveEdit(advancedUi->simpleRBSuffix, "SimpleOutput", "RecRBSuffix");
	SaveCheckBox(advancedUi->overwriteIfExists, "Output", "OverwriteIfExists");
	SaveCheckBox(advancedUi->streamDelayEnable, "Output", "DelayEnable");
	SaveSpinBox(advancedUi->streamDelaySec, "Output", "DelaySec");
	SaveCheckBox(advancedUi->streamDelayPreserve, "Output", "DelayPreserve");
	SaveCheckBox(advancedUi->reconnectEnable, "Output", "Reconnect");
	SaveSpinBox(advancedUi->reconnectRetryDelay, "Output", "RetryDelay");
	SaveSpinBox(advancedUi->reconnectMaxRetries, "Output", "MaxRetries");
	SaveComboData(advancedUi->bindToIP, "Output", "BindIP");
	SaveComboData(advancedUi->ipFamily, "Output", "IPFamily");
	SaveCheckBox(advancedUi->autoRemux, "Video", "AutoRemux");
	SaveCheckBox(advancedUi->dynBitrate, "Output", "DynamicBitrate");
}

static inline const char *OutputModeFromIdx(int idx)
{
	if (idx == 1) {
		return "Advanced";
	} else {
		return "Simple";
	}
}

static inline const char *RecTypeFromIdx(int idx)
{
	if (idx == 1) {
		return "FFmpeg";
	} else {
		return "Standard";
	}
}

static inline const char *SplitFileTypeFromIdx(int idx)
{
	if (idx == 1) {
		return "Size";
	} else if (idx == 2) {
		return "Manual";
	} else {
		return "Time";
	}
}

static void WriteJsonData(OBSPropertiesView *view, const char *path)
{
	if (!view || !WidgetChanged(view)) {
		return;
	}

	const OBSBasic *basic = OBSBasic::Get();
	const OBSProfile &currentProfile = basic->GetCurrentProfile();

	const std::filesystem::path jsonFilePath = currentProfile.path / std::filesystem::u8path(path);

	if (!jsonFilePath.empty()) {
		obs_data_t *settings = view->GetSettings();
		if (settings) {
			obs_data_save_json_safe(settings, jsonFilePath.u8string().c_str(), "tmp", "bak");
		}
	}
}

static void SaveTrackIndex(config_t *config, const char *section, const char *name, QAbstractButton *check1,
			   QAbstractButton *check2, QAbstractButton *check3, QAbstractButton *check4,
			   QAbstractButton *check5, QAbstractButton *check6)
{
	if (check1->isChecked()) {
		config_set_int(config, section, name, 1);
	} else if (check2->isChecked()) {
		config_set_int(config, section, name, 2);
	} else if (check3->isChecked()) {
		config_set_int(config, section, name, 3);
	} else if (check4->isChecked()) {
		config_set_int(config, section, name, 4);
	} else if (check5->isChecked()) {
		config_set_int(config, section, name, 5);
	} else if (check6->isChecked()) {
		config_set_int(config, section, name, 6);
	}
}

void OBSBasicSettings::SaveFormat(QComboBox *combo)
{
	QVariant v = combo->currentData();
	if (!v.isNull()) {
		auto format = v.value<FFmpegFormat>();
		config_set_string(main->Config(), "AdvOut", "FFFormat", format.name);
		config_set_string(main->Config(), "AdvOut", "FFFormatMimeType", format.mime_type);

		const char *ext = format.extensions;
		string extStr = ext ? ext : "";

		char *comma = strchr(&extStr[0], ',');
		if (comma) {
			*comma = 0;
		}

		config_set_string(main->Config(), "AdvOut", "FFExtension", extStr.c_str());
	} else {
		config_set_string(main->Config(), "AdvOut", "FFFormat", nullptr);
		config_set_string(main->Config(), "AdvOut", "FFFormatMimeType", nullptr);

		config_remove_value(main->Config(), "AdvOut", "FFExtension");
	}
}

void OBSBasicSettings::SaveEncoder(QComboBox *combo, const char *section, const char *value)
{
	QVariant v = combo->currentData();
	FFmpegCodec cd{};
	if (!v.isNull()) {
		cd = v.value<FFmpegCodec>();
	}

	config_set_int(main->Config(), section, QT_TO_UTF8(QString("%1Id").arg(value)), cd.id);
	if (cd.id != 0) {
		config_set_string(main->Config(), section, value, cd.name);
	} else {
		config_set_string(main->Config(), section, value, nullptr);
	}
}

void OBSBasicSettings::SaveOutputSettings()
{
	config_set_string(main->Config(), "Output", "Mode", OutputModeFromIdx(outputUi->outputMode->currentIndex()));

	QString encoder = outputUi->simpleOutStrEncoder->currentData().toString();
	const char *presetType;

	if (encoder == SIMPLE_ENCODER_QSV) {
		presetType = "QSVPreset";
	} else if (encoder == SIMPLE_ENCODER_QSV_AV1) {
		presetType = "QSVPreset";
	} else if (encoder == SIMPLE_ENCODER_NVENC) {
		presetType = "NVENCPreset2";
	} else if (encoder == SIMPLE_ENCODER_NVENC_AV1) {
		presetType = "NVENCPreset2";
	}
#ifdef ENABLE_HEVC
	else if (encoder == SIMPLE_ENCODER_AMD_HEVC) {
		presetType = "AMDPreset";
	} else if (encoder == SIMPLE_ENCODER_NVENC_HEVC) {
		presetType = "NVENCPreset2";
	}
#endif
	else if (encoder == SIMPLE_ENCODER_AMD) {
		presetType = "AMDPreset";
	} else if (encoder == SIMPLE_ENCODER_AMD_AV1) {
		presetType = "AMDAV1Preset";
	} else if (encoder == SIMPLE_ENCODER_APPLE_H264
#ifdef ENABLE_HEVC
		   || encoder == SIMPLE_ENCODER_APPLE_HEVC
#endif
	)
		/* The Apple encoders don't have presets like the other encoders
         do. This only exists to make sure that the x264 preset doesn't
         get overwritten with empty data. */
		presetType = "ApplePreset";
	else {
		presetType = "Preset";
	}

	SaveSpinBox(outputUi->simpleOutputVBitrate, "SimpleOutput", "VBitrate");
	SaveComboData(outputUi->simpleOutStrEncoder, "SimpleOutput", "StreamEncoder");
	SaveComboData(outputUi->simpleOutStrAEncoder, "SimpleOutput", "StreamAudioEncoder");
	SaveCombo(outputUi->simpleOutputABitrate, "SimpleOutput", "ABitrate");
	SaveEdit(outputUi->simpleOutputPath, "SimpleOutput", "FilePath");
	SaveCheckBox(outputUi->simpleNoSpace, "SimpleOutput", "FileNameWithoutSpace");
	SaveComboData(outputUi->simpleOutRecFormat, "SimpleOutput", "RecFormat2");
	SaveCheckBox(outputUi->simpleOutAdvanced, "SimpleOutput", "UseAdvanced");
	SaveCheckBox(outputUi->simpleStreamLowLatency, "SimpleOutput", "StreamLowLatency");
	if (encoder != "vaapi") {
		SaveComboData(outputUi->simpleOutPreset, "SimpleOutput", presetType);
	}
	SaveEdit(outputUi->simpleOutCustom, "SimpleOutput", "x264Settings");
	SaveComboData(outputUi->simpleOutRecQuality, "SimpleOutput", "RecQuality");
	SaveComboData(outputUi->simpleOutRecEncoder, "SimpleOutput", "RecEncoder");
	SaveComboData(outputUi->simpleOutRecAEncoder, "SimpleOutput", "RecAudioEncoder");
	SaveEdit(outputUi->simpleOutMuxCustom, "SimpleOutput", "MuxerCustom");
	SaveGroupBox(outputUi->simpleReplayBuf, "SimpleOutput", "RecRB");
	SaveSpinBox(outputUi->simpleRBSecMax, "SimpleOutput", "RecRBTime");
	SaveSpinBox(outputUi->simpleRBMegsMax, "SimpleOutput", "RecRBSize");
	config_set_int(main->Config(), "SimpleOutput", "RecTracks", SimpleOutGetSelectedAudioTracks());

	curAdvStreamEncoder = GetComboData(outputUi->advOutEncoder);

	SaveComboData(outputUi->advOutEncoder, "AdvOut", "Encoder");
	SaveComboData(outputUi->advOutAEncoder, "AdvOut", "AudioEncoder");
	SaveCombo(outputUi->advOutRescale, "AdvOut", "RescaleRes");
	SaveComboData(outputUi->advOutRescaleFilter, "AdvOut", "RescaleFilter");
	SaveTrackIndex(main->Config(), "AdvOut", "TrackIndex", outputUi->advOutTrack1, outputUi->advOutTrack2,
		       outputUi->advOutTrack3, outputUi->advOutTrack4, outputUi->advOutTrack5, outputUi->advOutTrack6);
	config_set_int(main->Config(), "AdvOut", "StreamMultiTrackAudioMixes", AdvOutGetStreamingSelectedAudioTracks());
	config_set_string(main->Config(), "AdvOut", "RecType", RecTypeFromIdx(outputUi->advOutRecType->currentIndex()));

	curAdvRecordEncoder = GetComboData(outputUi->advOutRecEncoder);

	SaveEdit(outputUi->advOutRecPath, "AdvOut", "RecFilePath");
	SaveCheckBox(outputUi->advOutNoSpace, "AdvOut", "RecFileNameWithoutSpace");
	SaveComboData(outputUi->advOutRecFormat, "AdvOut", "RecFormat2");
	SaveComboData(outputUi->advOutRecEncoder, "AdvOut", "RecEncoder");
	SaveComboData(outputUi->advOutRecAEncoder, "AdvOut", "RecAudioEncoder");
	SaveCombo(outputUi->advOutRecRescale, "AdvOut", "RecRescaleRes");
	SaveComboData(outputUi->advOutRecRescaleFilter, "AdvOut", "RecRescaleFilter");
	SaveEdit(outputUi->advOutMuxCustom, "AdvOut", "RecMuxerCustom");
	SaveCheckBox(outputUi->advOutSplitFile, "AdvOut", "RecSplitFile");
	config_set_string(main->Config(), "AdvOut", "RecSplitFileType",
			  SplitFileTypeFromIdx(outputUi->advOutSplitFileType->currentIndex()));
	SaveSpinBox(outputUi->advOutSplitFileTime, "AdvOut", "RecSplitFileTime");
	SaveSpinBox(outputUi->advOutSplitFileSize, "AdvOut", "RecSplitFileSize");

	config_set_int(main->Config(), "AdvOut", "RecTracks", AdvOutGetSelectedAudioTracks());

	config_set_int(main->Config(), "AdvOut", "FLVTrack", CurrentFLVTrack());

	config_set_bool(main->Config(), "AdvOut", "FFOutputToFile",
			outputUi->advOutFFType->currentIndex() == 0 ? true : false);
	SaveEdit(outputUi->advOutFFRecPath, "AdvOut", "FFFilePath");
	SaveCheckBox(outputUi->advOutFFNoSpace, "AdvOut", "FFFileNameWithoutSpace");
	SaveEdit(outputUi->advOutFFURL, "AdvOut", "FFURL");
	SaveFormat(outputUi->advOutFFFormat);
	SaveEdit(outputUi->advOutFFMCfg, "AdvOut", "FFMCustom");
	SaveSpinBox(outputUi->advOutFFVBitrate, "AdvOut", "FFVBitrate");
	SaveSpinBox(outputUi->advOutFFVGOPSize, "AdvOut", "FFVGOPSize");
	SaveCheckBox(outputUi->advOutFFUseRescale, "AdvOut", "FFRescale");
	SaveCheckBox(outputUi->advOutFFIgnoreCompat, "AdvOut", "FFIgnoreCompat");
	SaveCombo(outputUi->advOutFFRescale, "AdvOut", "FFRescaleRes");
	SaveEncoder(outputUi->advOutFFVEncoder, "AdvOut", "FFVEncoder");
	SaveEdit(outputUi->advOutFFVCfg, "AdvOut", "FFVCustom");
	SaveSpinBox(outputUi->advOutFFABitrate, "AdvOut", "FFABitrate");
	SaveEncoder(outputUi->advOutFFAEncoder, "AdvOut", "FFAEncoder");
	SaveEdit(outputUi->advOutFFACfg, "AdvOut", "FFACustom");
	config_set_int(main->Config(), "AdvOut", "FFAudioMixes",
		       (outputUi->advOutFFTrack1->isChecked() ? (1 << 0) : 0) |
			       (outputUi->advOutFFTrack2->isChecked() ? (1 << 1) : 0) |
			       (outputUi->advOutFFTrack3->isChecked() ? (1 << 2) : 0) |
			       (outputUi->advOutFFTrack4->isChecked() ? (1 << 3) : 0) |
			       (outputUi->advOutFFTrack5->isChecked() ? (1 << 4) : 0) |
			       (outputUi->advOutFFTrack6->isChecked() ? (1 << 5) : 0));
	SaveCombo(outputUi->advOutTrack1Bitrate, "AdvOut", "Track1Bitrate");
	SaveCombo(outputUi->advOutTrack2Bitrate, "AdvOut", "Track2Bitrate");
	SaveCombo(outputUi->advOutTrack3Bitrate, "AdvOut", "Track3Bitrate");
	SaveCombo(outputUi->advOutTrack4Bitrate, "AdvOut", "Track4Bitrate");
	SaveCombo(outputUi->advOutTrack5Bitrate, "AdvOut", "Track5Bitrate");
	SaveCombo(outputUi->advOutTrack6Bitrate, "AdvOut", "Track6Bitrate");
	SaveEdit(outputUi->advOutTrack1Name, "AdvOut", "Track1Name");
	SaveEdit(outputUi->advOutTrack2Name, "AdvOut", "Track2Name");
	SaveEdit(outputUi->advOutTrack3Name, "AdvOut", "Track3Name");
	SaveEdit(outputUi->advOutTrack4Name, "AdvOut", "Track4Name");
	SaveEdit(outputUi->advOutTrack5Name, "AdvOut", "Track5Name");
	SaveEdit(outputUi->advOutTrack6Name, "AdvOut", "Track6Name");

	if (vodTrackCheckbox) {
		SaveCheckBox(simpleVodTrack, "SimpleOutput", "VodTrackEnabled");
		SaveCheckBox(vodTrackCheckbox, "AdvOut", "VodTrackEnabled");
		SaveTrackIndex(main->Config(), "AdvOut", "VodTrackIndex", vodTrack[0], vodTrack[1], vodTrack[2],
			       vodTrack[3], vodTrack[4], vodTrack[5]);
	}

	SaveCheckBox(outputUi->advReplayBuf, "AdvOut", "RecRB");
	SaveSpinBox(outputUi->advRBSecMax, "AdvOut", "RecRBTime");
	SaveSpinBox(outputUi->advRBMegsMax, "AdvOut", "RecRBSize");

	WriteJsonData(streamEncoderProps, "streamEncoder.json");
	WriteJsonData(recordEncoderProps, "recordEncoder.json");
	main->ResetOutputs();
}

namespace {
const char *ChannelSetupFromIndex(int channelSetupIdx)
{
	static constexpr const char *kSetups[] = {"Mono", "Stereo", "2.1", "4.0", "4.1", "5.1", "7.1"};
	if (channelSetupIdx >= 0 && channelSetupIdx < 7) {
		return kSetups[channelSetupIdx];
	}
	return "Stereo";
}

double MeterDecayRateFromIndex(int decayIdx)
{
	if (decayIdx == 1) {
		return VOLUME_METER_DECAY_MEDIUM;
	}
	if (decayIdx == 2) {
		return VOLUME_METER_DECAY_SLOW;
	}
	return VOLUME_METER_DECAY_FAST;
}

void ResetGlobalAudioDevice(OBSBasic *main, const AudioBackendInfo::ResolvedBackend &resolvedInput, bool input,
			    QComboBox *combo, const char *name, uint32_t index)
{
	const char *srcId = input ? resolvedInput.inputSourceId.c_str() : App()->OutputAudioSource();
	const char *legacyKey =
		(input && !resolvedInput.legacySettingKey.empty()) ? resolvedInput.legacySettingKey.c_str() : nullptr;
	main->ResetAudioDevice(srcId, QT_TO_UTF8(GetComboData(combo)), Str(name), index, legacyKey,
			       input && resolvedInput.legacyMode);
}
} // namespace

void OBSBasicSettings::SaveAudioAdvancedSettings()
{
#ifdef OBS_SETTINGS_WINDOWS
	if (WidgetChanged(audioUi->disableAudioDucking)) {
		bool disable = audioUi->disableAudioDucking->isChecked();
		config_set_bool(App()->GetAppConfig(), "Audio", "DisableAudioDucking", disable);
		DisableAudioDucking(disable);
	}
#endif

	if (obs_audio_monitoring_available()) {
		QString lastMonitoringDevice = config_get_string(main->Config(), "Audio", "MonitoringDeviceId");
		SaveCombo(audioUi->monitoringDevice, "Audio", "MonitoringDeviceName");
		SaveComboData(audioUi->monitoringDevice, "Audio", "MonitoringDeviceId");

		QString newDevice = audioUi->monitoringDevice->currentData().toString();

		if (lastMonitoringDevice != newDevice) {
			obs_set_audio_monitoring_device(QT_TO_UTF8(audioUi->monitoringDevice->currentText()),
							QT_TO_UTF8(newDevice));

			blog(LOG_INFO, "Audio monitoring device:\n\tname: %s\n\tid: %s",
			     QT_TO_UTF8(audioUi->monitoringDevice->currentText()), QT_TO_UTF8(newDevice));
		}
	}
}

void OBSBasicSettings::SaveAudioSettings()
{
	QString sampleRateStr = audioUi->sampleRate->currentText();
	const char *channelSetup = ChannelSetupFromIndex(audioUi->channelSetup->currentIndex());
	int sampleRate = (sampleRateStr == "48 kHz") ? 48000 : 44100;

	if (WidgetChanged(audioUi->sampleRate)) {
		config_set_uint(main->Config(), "Audio", "SampleRate", static_cast<uint64_t>(sampleRate));
	}

	if (WidgetChanged(audioUi->channelSetup)) {
		config_set_string(main->Config(), "Audio", "ChannelSetup", channelSetup);
	}

	if (WidgetChanged(audioUi->meterDecayRate)) {
		config_set_double(main->Config(), "Audio", "MeterDecayRate",
				  MeterDecayRateFromIndex(audioUi->meterDecayRate->currentIndex()));

		emit main->profileSettingChanged("Audio", "MeterDecayRate");
	}

	if (WidgetChanged(audioUi->peakMeterType)) {
		uint32_t peakMeterTypeIdx = static_cast<uint32_t>(audioUi->peakMeterType->currentIndex());
		config_set_uint(main->Config(), "Audio", "PeakMeterType", peakMeterTypeIdx);

		emit main->profileSettingChanged("Audio", "PeakMeterType");
	}

	if (WidgetChanged(audioUi->lowLatencyBuffering)) {
		bool enableLLAudioBuffering = audioUi->lowLatencyBuffering->isChecked();
		config_set_bool(App()->GetUserConfig(), "Audio", "LowLatencyAudioBuffering", enableLLAudioBuffering);
	}

	for (auto &audioSource : audioSources) {
		auto source = OBSGetStrongRef(get<0>(audioSource));
		if (!source) {
			continue;
		}

		auto &ptmCB = get<1>(audioSource);
		auto &ptmSB = get<2>(audioSource);
		auto &pttCB = get<3>(audioSource);
		auto &pttSB = get<4>(audioSource);

		obs_source_enable_push_to_mute(source, ptmCB->isChecked());
		obs_source_set_push_to_mute_delay(source, static_cast<uint64_t>(ptmSB->value()));

		obs_source_enable_push_to_talk(source, pttCB->isChecked());
		obs_source_set_push_to_talk_delay(source, static_cast<uint64_t>(pttSB->value()));
	}

	const AudioBackendInfo::ResolvedBackend resolvedInput = PersistAndResolveAudioBackend(
		audioUi->audioBackend, main->Config(), App()->InputAudioSource(), WidgetChanged(audioUi->audioBackend));

	ResetGlobalAudioDevice(main, resolvedInput, false, audioUi->desktopAudioDevice1, "Basic.DesktopDevice1", 1);
	ResetGlobalAudioDevice(main, resolvedInput, false, audioUi->desktopAudioDevice2, "Basic.DesktopDevice2", 2);
	ResetGlobalAudioDevice(main, resolvedInput, true, audioUi->auxAudioDevice1, "Basic.AuxDevice1", 3);
	ResetGlobalAudioDevice(main, resolvedInput, true, audioUi->auxAudioDevice2, "Basic.AuxDevice2", 4);
	ResetGlobalAudioDevice(main, resolvedInput, true, audioUi->auxAudioDevice3, "Basic.AuxDevice3", 5);
	ResetGlobalAudioDevice(main, resolvedInput, true, audioUi->auxAudioDevice4, "Basic.AuxDevice4", 6);

	SaveAudioAdvancedSettings();

	main->SaveProject();
}

void OBSBasicSettings::SaveHotkeySettings()
{
	const auto &config = main->Config();

	using namespace std;

	std::vector<obs_key_combination> combinations;
	for (auto &hotkey : hotkeys) {
		auto &hw = *hotkey.second;
		if (!hw.Changed()) {
			continue;
		}

		hw.Save(combinations);

		if (!hotkey.first) {
			continue;
		}

		OBSDataArrayAutoRelease array = obs_hotkey_save(hw.id);
		OBSBasic::MarkSavedHotkeys(array);
		OBSDataAutoRelease bindings_data = obs_data_create();
		obs_data_set_array(bindings_data, "bindings", array);
		const char *json = obs_data_get_json(bindings_data);
		config_set_string(config, "Hotkeys", hw.name.c_str(), json);
	}
}

#define MINOR_SEPARATOR "------------------------------------------------"

static void AddChangedVal(std::string &changed, const char *str)
{
	if (changed.size()) {
		changed += ", ";
	}
	changed += str;
}

void OBSBasicSettings::SaveSettings()
{
	const bool saveGeneral = tabInitState.ShouldSave(SettingsTabPolicy::Tab::General, generalChanged);
	const bool saveStream1 = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Stream, stream1Changed);
	const bool saveOutputs = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Output, outputsChanged);
	const bool saveAudio = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Audio, audioChanged);
	const bool saveVideo = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Video, videoChanged);
	const bool saveHotkeys = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Hotkeys, hotkeysChanged);
	const bool saveA11y = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Accessibility, a11yChanged);
	const bool saveAdvanced = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Advanced, advancedChanged);
	const bool saveAppearance = tabInitState.ShouldSave(SettingsTabPolicy::Tab::Appearance, appearanceChanged);

	if (saveGeneral) {
		SaveGeneralSettings();
	}
	if (saveStream1) {
		SaveStream1Settings();
	}
	if (saveOutputs) {
		SaveOutputSettings();
	}
	if (saveAudio) {
		SaveAudioSettings();
	}
	if (saveVideo) {
		SaveVideoSettings();
	}
	if (saveHotkeys) {
		SaveHotkeySettings();
	}
	if (saveA11y) {
		SaveA11ySettings();
	}
	if (saveAdvanced) {
		SaveAdvancedSettings();
	}
	if (saveAppearance) {
		SaveAppearanceSettings();
	}
	if (saveVideo || saveAdvanced) {
		main->ResetVideo();
	}

	config_save_safe(main->Config(), "tmp", nullptr);
	config_save_safe(App()->GetUserConfig(), "tmp", nullptr);
	main->SaveProject();

	if (saveGeneral || saveStream1 || saveOutputs || saveAudio || saveVideo || saveHotkeys || saveA11y ||
	    saveAppearance || saveAdvanced) {
		std::string changed;
		if (saveGeneral) {
			AddChangedVal(changed, "general");
		}
		if (saveStream1) {
			AddChangedVal(changed, "stream 1");
		}
		if (saveOutputs) {
			AddChangedVal(changed, "outputs");
		}
		if (saveAudio) {
			AddChangedVal(changed, "audio");
		}
		if (saveVideo) {
			AddChangedVal(changed, "video");
		}
		if (saveHotkeys) {
			AddChangedVal(changed, "hotkeys");
		}
		if (saveA11y) {
			AddChangedVal(changed, "a11y");
		}
		if (saveAppearance) {
			AddChangedVal(changed, "appearance");
		}
		if (saveAdvanced) {
			AddChangedVal(changed, "advanced");
		}

		blog(LOG_INFO, "Settings changed (%s)", changed.c_str());
		blog(LOG_INFO, MINOR_SEPARATOR);
	}

	bool langChanged = tabInitState.ShouldCheckLangRestart() && (ui->language->currentIndex() != prevLangIndex);
	bool audioRestart = tabInitState.ShouldCheckAudioRestart() &&
			    (audioUi->channelSetup->currentIndex() != channelIndex ||
			     audioUi->sampleRate->currentIndex() != sampleRateIndex);
	bool browserHWAccelChanged =
		tabInitState.ShouldCheckBrowserHWAccelRestart() &&
		(advancedUi->browserHWAccel && advancedUi->browserHWAccel->isChecked() != prevBrowserAccel);

	if (langChanged || audioRestart || browserHWAccelChanged) {
		restart = true;
	} else {
		restart = false;
	}
}

bool OBSBasicSettings::QueryChanges()
{
	QMessageBox::StandardButton button;

	button = OBSMessageBox::question(this, QTStr("Basic.Settings.ConfirmTitle"), QTStr("Basic.Settings.Confirm"),
					 QMessageBox::Yes | QMessageBox::No | QMessageBox::Cancel);

	if (button == QMessageBox::Cancel) {
		return false;
	} else if (button == QMessageBox::Yes) {
		if (!QueryAllowedToClose()) {
			return false;
		}

		SaveSettings();
	} else {
		if (tabInitState.ShouldRestoreThemeOnDiscard() && savedTheme && savedTheme != App()->GetTheme()) {
			App()->SetTheme(savedTheme->id);
		}

		LoadSettings(true);
		restart = false;
	}

	ClearChanged();
	return true;
}

bool OBSBasicSettings::QueryAllowedToClose()
{
	if (!tabInitState.ShouldValidateOutputOnClose()) {
		return true;
	}

	bool simple = (outputUi->outputMode->currentIndex() == 0);

	bool invalidEncoder = false;
	bool invalidFormat = false;
	bool invalidTracks = false;
	if (simple) {
		if (outputUi->simpleOutRecEncoder->currentIndex() == -1 ||
		    outputUi->simpleOutStrEncoder->currentIndex() == -1 ||
		    outputUi->simpleOutRecAEncoder->currentIndex() == -1 ||
		    outputUi->simpleOutStrAEncoder->currentIndex() == -1) {
			invalidEncoder = true;
		}

		if (outputUi->simpleOutRecFormat->currentIndex() == -1) {
			invalidFormat = true;
		}

		QString qual = outputUi->simpleOutRecQuality->currentData().toString();
		QString format = outputUi->simpleOutRecFormat->currentData().toString();
		if (SimpleOutGetSelectedAudioTracks() == 0 && qual != "Stream" && format != "flv") {
			invalidTracks = true;
		}
	} else {
		// Report missing audio selections separately: recording and streaming
		// live on different tabs, and a stale profile may leave either empty.
		if (outputUi->advOutAEncoder->currentIndex() == -1) {
			SetPage(Pages::OUTPUT);
			outputUi->advOutTabs->setCurrentWidget(outputUi->advOutputStreamTab);
			outputUi->scrollArea_3->ensureWidgetVisible(outputUi->advOutAEncoder);
			OBSMessageBox::warning(this, QTStr("CodecCompat.StreamAudioMissingOnExit.Title"),
					       QTStr("CodecCompat.StreamAudioMissingOnExit.Text"));
			outputUi->advOutAEncoder->setFocus();
			return false;
		}
		if (outputUi->advOutRecType->currentIndex() == 0 && outputUi->advOutRecAEncoder->currentIndex() == -1) {
			SetPage(Pages::OUTPUT);
			outputUi->advOutTabs->setCurrentWidget(outputUi->advOutputRecordTab);
			outputUi->scrollArea_4->ensureWidgetVisible(outputUi->advOutRecAEncoder);
			OBSMessageBox::warning(this, QTStr("CodecCompat.RecordAudioMissingOnExit.Title"),
					       QTStr("CodecCompat.RecordAudioMissingOnExit.Text"));
			outputUi->advOutRecAEncoder->setFocus();
			return false;
		}
		if (outputUi->advOutRecEncoder->currentIndex() == -1 || outputUi->advOutEncoder->currentIndex() == -1) {
			invalidEncoder = true;
		}

		QString format = outputUi->advOutRecFormat->currentData().toString();
		if (AdvOutGetSelectedAudioTracks() == 0 && format != "flv") {
			invalidTracks = true;
		}
		if (AdvOutGetStreamingSelectedAudioTracks() == 0) {
			invalidTracks = true;
		}
	}

	if (invalidEncoder) {
		OBSMessageBox::warning(this, QTStr("CodecCompat.CodecMissingOnExit.Title"),
				       QTStr("CodecCompat.CodecMissingOnExit.Text"));
		return false;
	} else if (invalidFormat) {
		OBSMessageBox::warning(this, QTStr("CodecCompat.ContainerMissingOnExit.Title"),
				       QTStr("CodecCompat.ContainerMissingOnExit.Text"));
		return false;
	} else if (invalidTracks) {
		OBSMessageBox::warning(this, QTStr("OutputWarnings.NoTracksSelectedOnExit.Title"),
				       QTStr("OutputWarnings.NoTracksSelectedOnExit.Text"));
		return false;
	}

	return true;
}

void OBSBasicSettings::closeEvent(QCloseEvent *event)
{
	if (!AskIfCanCloseSettings()) {
		event->ignore();
	}
}

void OBSBasicSettings::showEvent(QShowEvent *event)
{
	QDialog::showEvent(event);

	/* Reduce the height of the widget area if too tall compared to the screen
	 * size (e.g., 720p) with potential window decoration (e.g., titlebar). */
	const int titleBarHeight = QApplication::style()->pixelMetric(QStyle::PM_TitleBarHeight);
	const int maxHeight = static_cast<int>(round(screen()->availableGeometry().height() - titleBarHeight));
	if (size().height() >= maxHeight) {
		resize(size().width(), maxHeight);
	}
}

void OBSBasicSettings::reject()
{
	if (AskIfCanCloseSettings()) {
		close();
	}
}

void OBSBasicSettings::on_listWidget_itemSelectionChanged()
{
	int row = ui->listWidget->currentRow();

	if (loading || row == pageIndex || row < 0 || row >= Pages::NUM_PAGES) {
		return;
	}

	if (row == Pages::HOTKEYS) {
		if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Hotkeys) && !hotkeysLoadQueued) {
			hotkeysLoadQueued = true;
			setCursor(Qt::BusyCursor);
			/* Look, I know this /feels/ wrong, but the specific issue we're dealing with
			 * here means that the UI locks up immediately even when using "invokeMethod".
			 * So the only way for the user to see the loading message on the page is to
			 * give the Qt event loop a tiny bit of time to switch to the hotkey page,
			 * and only then start loading. This could maybe be done by subclassing QWidget
			 * for the hotkey page and then using showEvent() but I *really* don't want
			 * to deal with that right now. I've got better things to do with my life
			 * than to work around this god damn stupid issue for something we'll remove
			 * soon enough anyway. So this solution it is. */
			QTimer::singleShot(1, this, [this]() {
				hotkeysLoadQueued = false;
				EnsurePageInitialized(Pages::HOTKEYS);
			});
		}
	} else {
		EnsurePageInitialized(row);
	}

	pageIndex = row;
}

void OBSBasicSettings::UpdateYouTubeAppDockSettings()
{
	if (!tabInitState.ShouldUpdateYouTubeDock()) {
		return;
	}

#if defined(BROWSER_AVAILABLE) && defined(YOUTUBE_ENABLED)
	if (cef_js_avail) {
		std::string service = streamUi->service->currentText().toStdString();
		if (IsYouTubeService(service)) {
			if (!main->GetYouTubeAppDock()) {
				main->NewYouTubeAppDock();
			}
			main->GetYouTubeAppDock()->SettingsUpdated(!IsYouTubeService(service) || stream1Changed);
		} else {
			if (main->GetYouTubeAppDock()) {
				main->GetYouTubeAppDock()->AccountDisconnected();
			}
			main->DeleteYouTubeAppDock();
		}
	}
#endif
}

void OBSBasicSettings::on_buttonBox_clicked(QAbstractButton *button)
{
	QDialogButtonBox::ButtonRole val = ui->buttonBox->buttonRole(button);

	if (val == QDialogButtonBox::ApplyRole || val == QDialogButtonBox::AcceptRole) {
		if (!QueryAllowedToClose()) {
			return;
		}

		SaveSettings();

		UpdateYouTubeAppDockSettings();
		ClearChanged();
	}

	if (val == QDialogButtonBox::AcceptRole || val == QDialogButtonBox::RejectRole) {
		if (val == QDialogButtonBox::RejectRole) {
			if (tabInitState.ShouldRestoreThemeOnDiscard() && savedTheme &&
			    savedTheme != App()->GetTheme()) {
				App()->SetTheme(savedTheme->id);
			}
		}
		ClearChanged();
		close();
	}
}

void OBSBasicSettings::SimpleOutputBrowseClicked()
{
	QString dir = SelectDirectory(this, QTStr("Basic.Settings.Output.SelectDirectory"),
				      outputUi->simpleOutputPath->text());
	if (dir.isEmpty()) {
		return;
	}

	outputUi->simpleOutputPath->setText(dir);
}

void OBSBasicSettings::AdvOutRecPathBrowseClicked()
{
	QString dir =
		SelectDirectory(this, QTStr("Basic.Settings.Output.SelectDirectory"), outputUi->advOutRecPath->text());
	if (dir.isEmpty()) {
		return;
	}

	outputUi->advOutRecPath->setText(dir);
}

void OBSBasicSettings::AdvOutFFPathBrowseClicked()
{
	QString dir =
		SelectDirectory(this, QTStr("Basic.Settings.Output.SelectDirectory"), outputUi->advOutRecPath->text());
	if (dir.isEmpty()) {
		return;
	}

	outputUi->advOutFFRecPath->setText(dir);
}

void OBSBasicSettings::AdvOutEncoderChanged()
{
	QString encoder = GetComboData(outputUi->advOutEncoder);
	if (!loading) {
		bool loadSettings = encoder == curAdvStreamEncoder;

		delete streamEncoderProps;
		streamEncoderProps = CreateEncoderPropertyView(QT_TO_UTF8(encoder),
							       loadSettings ? "streamEncoder.json" : nullptr, true);
		streamEncoderProps->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Minimum);
		outputUi->advOutEncoderLayout->addWidget(streamEncoderProps);
	}

	outputUi->advOutUseRescale->setVisible(true);
	outputUi->advOutRescale->setVisible(true);
}

void OBSBasicSettings::AdvOutRecEncoderChanged(int idx)
{
	if (!loading) {
		delete recordEncoderProps;
		recordEncoderProps = nullptr;
	}

	if (idx <= 0) {
		outputUi->advOutRecUseRescale->setVisible(false);
		outputUi->advOutRecRescaleContainer->setVisible(false);
		outputUi->advOutRecEncoderProps->setVisible(false);
		return;
	}

	QString encoder = GetComboData(outputUi->advOutRecEncoder);
	bool loadSettings = encoder == curAdvRecordEncoder;

	if (!loading) {
		recordEncoderProps = CreateEncoderPropertyView(QT_TO_UTF8(encoder),
							       loadSettings ? "recordEncoder.json" : nullptr, true);
		recordEncoderProps->setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Minimum);
		outputUi->advOutRecEncoderProps->layout()->addWidget(recordEncoderProps);
		connect(recordEncoderProps, &OBSPropertiesView::Changed, this,
			&OBSBasicSettings::AdvReplayBufferChanged);
	}

	outputUi->advOutRecUseRescale->setVisible(true);
	outputUi->advOutRecRescaleContainer->setVisible(true);
	outputUi->advOutRecEncoderProps->setVisible(true);
}

void OBSBasicSettings::AdvOutFFIgnoreCompatChanged()
{
	/* Little hack to reload codecs when checked */
	AdvOutFFFormatChanged(outputUi->advOutFFFormat->currentIndex());
}

#define DEFAULT_CONTAINER_STR QTStr("Basic.Settings.Output.Adv.FFmpeg.FormatDescDef")

void OBSBasicSettings::AdvOutFFFormatChanged(int idx)
{
	const QVariant itemDataVariant = outputUi->advOutFFFormat->itemData(idx);

	if (!itemDataVariant.isNull()) {
		auto format = itemDataVariant.value<FFmpegFormat>();
		SetAdvOutputFFmpegEnablement(FFmpegCodecType::AUDIO, format.HasAudio(), false);
		SetAdvOutputFFmpegEnablement(FFmpegCodecType::VIDEO, format.HasVideo(), false);
		ReloadCodecs(format);

		outputUi->advOutFFFormatDesc->setText(format.long_name);

		FFmpegCodec defaultAudioCodecDesc = format.GetDefaultEncoder(FFmpegCodecType::AUDIO);
		FFmpegCodec defaultVideoCodecDesc = format.GetDefaultEncoder(FFmpegCodecType::VIDEO);
		SelectEncoder(outputUi->advOutFFAEncoder, defaultAudioCodecDesc.name, defaultAudioCodecDesc.id);
		SelectEncoder(outputUi->advOutFFVEncoder, defaultVideoCodecDesc.name, defaultVideoCodecDesc.id);
	} else {
		outputUi->advOutFFAEncoder->blockSignals(true);
		outputUi->advOutFFVEncoder->blockSignals(true);
		outputUi->advOutFFAEncoder->clear();
		outputUi->advOutFFVEncoder->clear();

		outputUi->advOutFFFormatDesc->setText(DEFAULT_CONTAINER_STR);
	}
}

void OBSBasicSettings::AdvOutFFAEncoderChanged(int idx)
{
	const QVariant itemDataVariant = outputUi->advOutFFAEncoder->itemData(idx);
	if (!itemDataVariant.isNull()) {
		auto desc = itemDataVariant.value<FFmpegCodec>();
		SetAdvOutputFFmpegEnablement(FFmpegCodecType::AUDIO, desc.id != 0 || desc.name != nullptr, true);
	}
}

void OBSBasicSettings::AdvOutFFVEncoderChanged(int idx)
{
	const QVariant itemDataVariant = outputUi->advOutFFVEncoder->itemData(idx);
	if (!itemDataVariant.isNull()) {
		auto desc = itemDataVariant.value<FFmpegCodec>();
		SetAdvOutputFFmpegEnablement(FFmpegCodecType::VIDEO, desc.id != 0 || desc.name != nullptr, true);
	}
}

void OBSBasicSettings::AdvOutFFTypeChanged(int idx)
{
	outputUi->advOutFFNoSpace->setHidden(idx != 0);
}

#define INVALID_RES_STR "Basic.Settings.Video.InvalidResolution"

static bool ValidResolutions(Ui::OBSBasicSettings *ui)
{
	QString baseRes = ui->baseResolution->lineEdit()->text();
	uint32_t cx, cy;

	if (!ConvertResText(QT_TO_UTF8(baseRes), cx, cy)) {
		ui->videoMsg->setText(QTStr(INVALID_RES_STR));
		return false;
	}

	bool lockedOutRes = !ui->outputResolution->isEditable();
	if (!lockedOutRes) {
		QString outRes = ui->outputResolution->lineEdit()->text();
		if (!ConvertResText(QT_TO_UTF8(outRes), cx, cy)) {
			ui->videoMsg->setText(QTStr(INVALID_RES_STR));
			return false;
		}
	}

	ui->videoMsg->setText("");
	return true;
}

void OBSBasicSettings::RecalcOutputResPixels(const char *resText)
{
	uint32_t newCX;
	uint32_t newCY;

	if (ConvertResText(resText, newCX, newCY) && newCX && newCY) {
		outputCX = newCX;
		outputCY = newCY;

		auto aspect = aspect_ratio(outputCX, outputCY);

		ui->scaledAspect->setText(
			QTStr("AspectRatio")
				.arg(QString::number(std::get<0>(aspect)), QString::number(std::get<1>(aspect))));
	}
}

bool OBSBasicSettings::AskIfCanCloseSettings()
{
	bool canCloseSettings = false;

	if (!Changed() || QueryChanges()) {
		canCloseSettings = true;
	}

	if (forceAuthReload) {
		main->auth->Save();
		main->auth->Load();
		forceAuthReload = false;
	}

	if (forceUpdateCheck) {
		main->CheckForUpdates(false);
		forceUpdateCheck = false;
	}

	return canCloseSettings;
}

void OBSBasicSettings::FilenameFormattingEdited(const QString &text)
{
	QString safeStr = text;

#ifdef OBS_SETTINGS_FILENAME_UNSAFE
	safeStr.replace(QRegularExpression(OBS_SETTINGS_FILENAME_UNSAFE), "");
#else
	// TODO: Add filtering for other platforms
#endif

	if (text != safeStr) {
		advancedUi->filenameFormatting->setText(safeStr);
	}
}

void OBSBasicSettings::on_outputResolution_editTextChanged(const QString &text)
{
	if (!loading) {
		RecalcOutputResPixels(QT_TO_UTF8(text));
		LoadDownscaleFilters();
	}
}

void OBSBasicSettings::on_baseResolution_editTextChanged(const QString &text)
{
	if (!loading && ValidResolutions(ui.get())) {
		QString baseResolution = text;
		uint32_t cx, cy;

		ConvertResText(QT_TO_UTF8(baseResolution), cx, cy);

		auto aspect = aspect_ratio(cx, cy);

		ui->baseAspect->setText(
			QTStr("AspectRatio")
				.arg(QString::number(std::get<0>(aspect)), QString::number(std::get<1>(aspect))));

		ResetDownscales(cx, cy);
	}
}

void OBSBasicSettings::GeneralChanged()
{
	if (!loading) {
		generalChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::Stream1Changed()
{
	if (!loading) {
		stream1Changed = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::OutputsChanged()
{
	if (!loading) {
		outputsChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);

		UpdateMultitrackVideo();
	}
}

void OBSBasicSettings::AudioChanged()
{
	if (!loading) {
		audioChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::AudioChangedRestart()
{
	audioUi->audioMsg->setVisible(false);

	if (!loading) {
		int currentChannelIndex = audioUi->channelSetup->currentIndex();
		int currentSampleRateIndex = audioUi->sampleRate->currentIndex();
		bool currentLLAudioBufVal = audioUi->lowLatencyBuffering->isChecked();

		if (currentChannelIndex != channelIndex || currentSampleRateIndex != sampleRateIndex ||
		    currentLLAudioBufVal != llBufferingEnabled) {
			audioUi->audioMsg->setText(QTStr("Basic.Settings.ProgramRestart"));
			audioUi->audioMsg->setVisible(true);
		} else {
			audioUi->audioMsg->setText("");
		}

		audioChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::ReloadAudioSources()
{
	if (!tabInitState.ShouldHandleAudioSourceReload()) {
		return;
	}
	LoadAudioSources();
}

#define MULTI_CHANNEL_WARNING "Basic.Settings.Audio.MultichannelWarning"

void OBSBasicSettings::SpeakerLayoutChanged(int idx)
{
	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		if (loading) {
			UpdateAudioWarnings();
			return;
		}
		EnsurePageInitialized(Pages::OUTPUT);
	}

	QByteArray speakerLayout = audioUi->channelSetup->itemText(idx).toUtf8();
	bool surround = IsSurround(speakerLayout.constData());
	bool isOpus = outputUi->simpleOutStrAEncoder->currentData().toString() == "opus";

	if (surround) {
		/*
		 * Display all bitrates
		 */
		PopulateSimpleBitrates(outputUi->simpleOutputABitrate, isOpus);

		string stream_encoder_id = outputUi->advOutAEncoder->currentData().toString().toStdString();
		string record_encoder_id = outputUi->advOutRecAEncoder->currentData().toString().toStdString();
		PopulateAdvancedBitrates(
			{outputUi->advOutTrack1Bitrate, outputUi->advOutTrack2Bitrate, outputUi->advOutTrack3Bitrate,
			 outputUi->advOutTrack4Bitrate, outputUi->advOutTrack5Bitrate, outputUi->advOutTrack6Bitrate},
			stream_encoder_id.c_str(),
			record_encoder_id == "none" ? stream_encoder_id.c_str() : record_encoder_id.c_str());
	} else {
		/*
		 * Reset audio bitrate for simple and adv mode, update list of
		 * bitrates and save setting.
		 */
		RestrictResetBitrates({outputUi->simpleOutputABitrate, outputUi->advOutTrack1Bitrate,
				       outputUi->advOutTrack2Bitrate, outputUi->advOutTrack3Bitrate,
				       outputUi->advOutTrack4Bitrate, outputUi->advOutTrack5Bitrate,
				       outputUi->advOutTrack6Bitrate},
				      320);

		SaveCombo(outputUi->simpleOutputABitrate, "SimpleOutput", "ABitrate");
		SaveCombo(outputUi->advOutTrack1Bitrate, "AdvOut", "Track1Bitrate");
		SaveCombo(outputUi->advOutTrack2Bitrate, "AdvOut", "Track2Bitrate");
		SaveCombo(outputUi->advOutTrack3Bitrate, "AdvOut", "Track3Bitrate");
		SaveCombo(outputUi->advOutTrack4Bitrate, "AdvOut", "Track4Bitrate");
		SaveCombo(outputUi->advOutTrack5Bitrate, "AdvOut", "Track5Bitrate");
		SaveCombo(outputUi->advOutTrack6Bitrate, "AdvOut", "Track6Bitrate");
	}

	UpdateAudioWarnings();
}

void OBSBasicSettings::HideOBSWindowWarning(Qt::CheckState state)
{
	if (loading || state == Qt::Unchecked) {
		return;
	}

	if (config_get_bool(App()->GetUserConfig(), "General", "WarnedAboutHideOBSFromCapture")) {
		return;
	}

	OBSMessageBox::information(this, QTStr("Basic.Settings.General.HideOBSWindowsFromCapture"),
				   QTStr("Basic.Settings.General.HideOBSWindowsFromCapture.Message"));

	config_set_bool(App()->GetUserConfig(), "General", "WarnedAboutHideOBSFromCapture", true);
	config_save_safe(App()->GetUserConfig(), "tmp", nullptr);
}

/*
 * resets current bitrate if too large and restricts the number of bitrates
 * displayed when multichannel OFF
 */

void RestrictResetBitrates(initializer_list<QComboBox *> boxes, int maxbitrate)
{
	for (auto box : boxes) {
		int idx = box->currentIndex();
		int max_bitrate = FindClosestAvailableAudioBitrate(box, maxbitrate);
		int count = box->count();
		int max_idx = box->findText(QT_UTF8(std::to_string(max_bitrate).c_str()));

		for (int i = (count - 1); i > max_idx; i--) {
			box->removeItem(i);
		}

		if (idx > max_idx) {
			int default_bitrate = FindClosestAvailableAudioBitrate(box, maxbitrate / 2);
			int default_idx = box->findText(QT_UTF8(std::to_string(default_bitrate).c_str()));

			box->setCurrentIndex(default_idx);
			box->setProperty("changed", QVariant(true));
		} else {
			box->setCurrentIndex(idx);
		}
	}
}

void OBSBasicSettings::AdvancedChangedRestart()
{
	advancedUi->advancedMsg->setVisible(false);

	if (!loading) {
		advancedChanged = true;
		advancedUi->advancedMsg->setText(QTStr("Basic.Settings.ProgramRestart"));
		advancedUi->advancedMsg->setVisible(true);
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::VideoChangedResolution()
{
	if (!loading && ValidResolutions(ui.get())) {
		videoChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::VideoChanged()
{
	if (!loading) {
		videoChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::HotkeysChanged()
{
	using namespace std;
	if (loading) {
		return;
	}

	hotkeysChanged = any_of(begin(hotkeys), end(hotkeys), [](const pair<bool, QPointer<OBSHotkeyWidget>> &hotkey) {
		const auto &hw = *hotkey.second;
		return hw.Changed();
	});

	if (hotkeysChanged) {
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::SearchHotkeys(const QString &text, obs_key_combination_t filterCombo)
{

	if (ui->hotkeyFormLayout->rowCount() == 0) {
		return;
	}

	std::vector<obs_key_combination_t> combos;
	bool showHotkey;
	ui->hotkeyScrollArea->ensureVisible(0, 0);

	QLayoutItem *hotkeysItem = ui->hotkeyFormLayout->itemAt(0);
	QWidget *hotkeys_widget = hotkeysItem->widget();
	if (!hotkeys_widget) {
		return;
	}

	QFormLayout *hotkeysLayout = qobject_cast<QFormLayout *>(hotkeys_widget->layout());
	hotkeysLayout->setEnabled(false);

	QString needle = text.toLower();

	for (int i = 0; i < hotkeysLayout->rowCount(); i++) {
		auto label = hotkeysLayout->itemAt(i, QFormLayout::LabelRole);
		if (!label) {
			continue;
		}

		OBSHotkeyLabel *item = qobject_cast<OBSHotkeyLabel *>(label->widget());
		if (!item) {
			continue;
		}

		QString fullname = item->property("fullName").value<QString>();

		showHotkey = needle.isEmpty() || fullname.toLower().contains(needle);

		if (showHotkey && !obs_key_combination_is_empty(filterCombo)) {
			showHotkey = false;

			item->widget->GetCombinations(combos);
			for (auto combo : combos) {
				if (combo == filterCombo) {
					showHotkey = true;
					break;
				}
			}
		}

		label->widget()->setVisible(showHotkey);

		auto field = hotkeysLayout->itemAt(i, QFormLayout::FieldRole);
		if (field) {
			field->widget()->setVisible(showHotkey);
		}
	}
	hotkeysLayout->setEnabled(true);
}

void OBSBasicSettings::on_hotkeyFilterReset_clicked()
{
	ui->hotkeyFilterSearch->setText("");
	ui->hotkeyFilterInput->ResetKey();
}

void OBSBasicSettings::on_hotkeyFilterSearch_textChanged(const QString text)
{
	SearchHotkeys(text, ui->hotkeyFilterInput->key);
}

void OBSBasicSettings::on_hotkeyFilterInput_KeyChanged(obs_key_combination_t combo)
{
	SearchHotkeys(ui->hotkeyFilterSearch->text(), combo);
}

namespace std {
template<> struct hash<obs_key_combination_t> {
	size_t operator()(obs_key_combination_t value) const
	{
		size_t h1 = hash<uint32_t>{}(value.modifiers);
		size_t h2 = hash<int>{}(value.key);
		// Same as boost::hash_combine()
		h2 ^= h1 + 0x9e3779b9 + (h2 << 6) + (h2 >> 2);
		return h2;
	}
};
} // namespace std

bool OBSBasicSettings::ScanDuplicateHotkeys(QFormLayout *layout)
{
	typedef struct assignment {
		OBSHotkeyLabel *label;
		OBSHotkeyEdit *edit;
	} assignment;

	unordered_map<obs_key_combination_t, vector<assignment>> assignments;
	vector<OBSHotkeyLabel *> items;
	bool hasDupes = false;

	for (int i = 0; i < layout->rowCount(); i++) {
		auto label = layout->itemAt(i, QFormLayout::LabelRole);
		if (!label) {
			continue;
		}
		OBSHotkeyLabel *item = qobject_cast<OBSHotkeyLabel *>(label->widget());
		if (!item) {
			continue;
		}

		items.push_back(item);

		for (auto &edit : item->widget->edits) {
			edit->hasDuplicate = false;

			if (obs_key_combination_is_empty(edit->key)) {
				continue;
			}

			for (assignment &assign : assignments[edit->key]) {
				if (item->pairPartner == assign.label) {
					continue;
				}

				assign.edit->hasDuplicate = true;
				edit->hasDuplicate = true;
				hasDupes = true;
			}

			assignments[edit->key].push_back({item, edit});
		}
	}

	for (auto *item : items) {
		for (auto &edit : item->widget->edits) {
			edit->UpdateDuplicationState();
		}
	}

	return hasDupes;
}

void OBSBasicSettings::ReloadHotkeys(obs_hotkey_id ignoreKey)
{
	if (!tabInitState.ShouldHandleHotkeyReload()) {
		return;
	}
	LoadHotkeySettings(ignoreKey);
}

void OBSBasicSettings::A11yChanged()
{
	if (!loading) {
		a11yChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::AppearanceChanged()
{
	if (!loading) {
		appearanceChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::AdvancedChanged()
{
	if (!loading) {
		advancedChanged = true;
		sender()->setProperty("changed", QVariant(true));
		EnableApplyButton(true);
	}
}

void OBSBasicSettings::AdvOutSplitFileChanged()
{
	bool splitFile = outputUi->advOutSplitFile->isChecked();
	int splitFileType = splitFile ? outputUi->advOutSplitFileType->currentIndex() : -1;

	outputUi->advOutSplitFileType->setEnabled(splitFile);
	outputUi->advOutSplitFileTimeLabel->setVisible(splitFileType == 0);
	outputUi->advOutSplitFileTime->setVisible(splitFileType == 0);
	outputUi->advOutSplitFileSizeLabel->setVisible(splitFileType == 1);
	outputUi->advOutSplitFileSize->setVisible(splitFileType == 1);
}

static void DisableIncompatibleCodecs(QComboBox *cbox, const QString &format, const QString &formatName,
				      const QString &streamEncoder)
{
	QString strEncLabel = QTStr("Basic.Settings.Output.Adv.Recording.UseStreamEncoder");
	QString recEncoder = cbox->currentData().toString();

	/* Check if selected encoders and output format are compatible, disable incompatible items. */
	bool currentCompatible = true;
	for (int idx = 0; idx < cbox->count(); idx++) {
		QString encName = cbox->itemData(idx).toString();
		string encoderId = (encName == "none") ? streamEncoder.toStdString() : encName.toStdString();
		QString encDisplayName = (encName == "none") ? strEncLabel
							     : obs_encoder_get_display_name(encoderId.c_str());

		/* Something has gone horribly wrong and there's no encoder */
		if (encoderId.empty()) {
			continue;
		}

		if (obs_get_encoder_caps(encoderId.c_str()) & OBS_ENCODER_CAP_DEPRECATED) {
			encDisplayName += " (" + QTStr("Deprecated") + ")";
		}

		const char *codec = obs_get_encoder_codec(encoderId.c_str());

		bool is_compatible = ContainerSupportsCodec(format.toStdString(), codec);
		/* Fall back to FFmpeg check if codec not one of the built-in ones. */
		if (!is_compatible && !IsBuiltinCodec(codec)) {
			string ext = GetFormatExt(QT_TO_UTF8(format));
			is_compatible = FFCodecAndFormatCompatible(codec, ext.c_str());
		}

		QStandardItemModel *model = dynamic_cast<QStandardItemModel *>(cbox->model());
		QStandardItem *item = model->item(idx);

		if (is_compatible) {
			item->setFlags(Qt::ItemIsSelectable | Qt::ItemIsEnabled);
		} else {
			if (recEncoder == encName) {
				currentCompatible = false;
			}

			item->setFlags(Qt::NoItemFlags);
			encDisplayName += " ";
			encDisplayName += QTStr("CodecCompat.Incompatible").arg(formatName);
		}

		item->setText(encDisplayName);
	}

	// Set to invalid entry if encoder was incompatible
	if (!currentCompatible) {
		cbox->setCurrentIndex(-1);
	}
}

void OBSBasicSettings::AdvOutRecCheckCodecs()
{
	QString recFormat = outputUi->advOutRecFormat->currentData().toString();
	QString recFormatName = outputUi->advOutRecFormat->currentText();

	/* Set tooltip if available */
	QString tooltip = QTStr(QT_TO_UTF8(("Basic.Settings.Output.Format.TT." + recFormat)));

	if (!tooltip.startsWith("Basic.Settings.Output")) {
		outputUi->advOutRecFormat->setToolTip(tooltip);
	} else {
		outputUi->advOutRecFormat->setToolTip(nullptr);
	}

	QString streamEncoder = outputUi->advOutEncoder->currentData().toString();
	QString streamAudioEncoder = outputUi->advOutAEncoder->currentData().toString();

	int oldVEncoderIdx = outputUi->advOutRecEncoder->currentIndex();
	int oldAEncoderIdx = outputUi->advOutRecAEncoder->currentIndex();
	DisableIncompatibleCodecs(outputUi->advOutRecEncoder, recFormat, recFormatName, streamEncoder);
	DisableIncompatibleCodecs(outputUi->advOutRecAEncoder, recFormat, recFormatName, streamAudioEncoder);

	/* Only invoke AdvOutRecCheckWarnings() if it wouldn't already have
	 * been triggered by one of the encoder selections being reset. */
	if (outputUi->advOutRecEncoder->currentIndex() == oldVEncoderIdx &&
	    outputUi->advOutRecAEncoder->currentIndex() == oldAEncoderIdx) {
		AdvOutRecCheckWarnings();
	}
}

void OBSBasicSettings::AdvOutRecCheckWarnings()
{
	auto Checked = [](QCheckBox *box) {
		return box->isChecked() ? 1u : 0u;
	};

	QString errorMsg;
	QString warningMsg;
	uint32_t tracks = Checked(outputUi->advOutRecTrack1) + Checked(outputUi->advOutRecTrack2) +
			  Checked(outputUi->advOutRecTrack3) + Checked(outputUi->advOutRecTrack4) +
			  Checked(outputUi->advOutRecTrack5) + Checked(outputUi->advOutRecTrack6);

	bool useStreamEncoder = outputUi->advOutRecEncoder->currentIndex() == 0;
	if (useStreamEncoder) {
		if (!warningMsg.isEmpty()) {
			warningMsg += "\n\n";
		}
		warningMsg += QTStr("OutputWarnings.CannotPause");
	}

	QString recFormat = outputUi->advOutRecFormat->currentData().toString();

	if (recFormat == "flv") {
		outputUi->advRecTrackWidget->setCurrentWidget(outputUi->flvTracks);
	} else {
		outputUi->advRecTrackWidget->setCurrentWidget(outputUi->recTracks);

		if (tracks == 0) {
			errorMsg = QTStr("OutputWarnings.NoTracksSelected");
		}
	}

	if (recFormat == "mp4" || recFormat == "mov") {
		if (!warningMsg.isEmpty()) {
			warningMsg += "\n\n";
		}

		warningMsg += QTStr("OutputWarnings.MP4Recording");
	}
	UpdateAutoRemuxText();

	// Show warning if codec selection was reset to an invalid state
	if (outputUi->advOutRecEncoder->currentIndex() == -1 || outputUi->advOutRecAEncoder->currentIndex() == -1) {
		if (!warningMsg.isEmpty()) {
			warningMsg += "\n\n";
		}

		warningMsg += QTStr("OutputWarnings.CodecIncompatible");
	}

	delete advOutRecWarning;

	if (!errorMsg.isEmpty() || !warningMsg.isEmpty()) {
		advOutRecWarning = new QLabel(errorMsg.isEmpty() ? warningMsg : errorMsg, this);
		advOutRecWarning->setProperty("class", errorMsg.isEmpty() ? "text-warning" : "text-danger");
		advOutRecWarning->setWordWrap(true);

		outputUi->advOutRecInfoLayout->addWidget(advOutRecWarning);
	}
}

static inline QString MakeMemorySizeString(int bitrate, int seconds)
{
	QString str = QTStr("Basic.Settings.Advanced.StreamDelay.MemoryUsage");
	int megabytes = bitrate * seconds / 1000 / 8;

	return str.arg(QString::number(megabytes));
}

void OBSBasicSettings::UpdateSimpleOutStreamDelayEstimate()
{
	int seconds = advancedUi->streamDelaySec->value();
	int vBitrate = outputUi->simpleOutputVBitrate->value();
	int aBitrate = outputUi->simpleOutputABitrate->currentText().toInt();

	QString msg = MakeMemorySizeString(vBitrate + aBitrate, seconds);

	advancedUi->streamDelayInfo->setText(msg);
}

void OBSBasicSettings::UpdateAdvOutStreamDelayEstimate()
{
	if (!streamEncoderProps) {
		return;
	}

	OBSData settings = streamEncoderProps->GetSettings();
	int trackIndex = static_cast<int>(config_get_int(main->Config(), "AdvOut", "TrackIndex"));
	QString aBitrateText;

	switch (trackIndex) {
	case 1:
		aBitrateText = outputUi->advOutTrack1Bitrate->currentText();
		break;
	case 2:
		aBitrateText = outputUi->advOutTrack2Bitrate->currentText();
		break;
	case 3:
		aBitrateText = outputUi->advOutTrack3Bitrate->currentText();
		break;
	case 4:
		aBitrateText = outputUi->advOutTrack4Bitrate->currentText();
		break;
	case 5:
		aBitrateText = outputUi->advOutTrack5Bitrate->currentText();
		break;
	case 6:
		aBitrateText = outputUi->advOutTrack6Bitrate->currentText();
		break;
	}

	int seconds = advancedUi->streamDelaySec->value();
	int vBitrate = (int)obs_data_get_int(settings, "bitrate");
	int aBitrate = aBitrateText.toInt();

	QString msg = MakeMemorySizeString(vBitrate + aBitrate, seconds);

	advancedUi->streamDelayInfo->setText(msg);
}

static const char *AdvOutTrackBitrateKey(int trackIndex)
{
	switch (trackIndex) {
	case 2:
		return "Track2Bitrate";
	case 3:
		return "Track3Bitrate";
	case 4:
		return "Track4Bitrate";
	case 5:
		return "Track5Bitrate";
	case 6:
		return "Track6Bitrate";
	default:
		return "Track1Bitrate";
	}
}

static int SavedAdvOutStreamDelayBitrate(config_t *config, const OBSProfile &profile)
{
	const int trackIndex = static_cast<int>(config_get_int(config, "AdvOut", "TrackIndex"));
	const int aBitrate = static_cast<int>(config_get_uint(config, "AdvOut", AdvOutTrackBitrateKey(trackIndex)));

	int vBitrate = 0;
	const std::filesystem::path jsonFilePath = profile.path / std::filesystem::u8path("streamEncoder.json");
	if (!jsonFilePath.empty()) {
		OBSDataAutoRelease saved = obs_data_create_from_json_file_safe(jsonFilePath.u8string().c_str(), "bak");
		if (saved) {
			vBitrate = static_cast<int>(obs_data_get_int(saved, "bitrate"));
		}
	}

	return vBitrate + aBitrate;
}

static int SavedStreamDelayBitrate(config_t *config, const OBSProfile &profile, bool simpleOutput)
{
	if (simpleOutput) {
		const int vBitrate = static_cast<int>(config_get_uint(config, "SimpleOutput", "VBitrate"));
		const int aBitrate = static_cast<int>(config_get_uint(config, "SimpleOutput", "ABitrate"));
		return vBitrate + aBitrate;
	}

	return SavedAdvOutStreamDelayBitrate(config, profile);
}

void OBSBasicSettings::UpdateStreamDelayEstimate()
{
	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		if (tabInitState.IsInitialized(SettingsTabPolicy::Tab::Advanced)) {
			const int seconds = advancedUi->streamDelaySec->value();
			const int totalBitrate = SavedStreamDelayBitrate(main->Config(), main->GetCurrentProfile(),
									 CurrentIsSimpleOutputMode());
			advancedUi->streamDelayInfo->setText(MakeMemorySizeString(totalBitrate, seconds));
		}
		UpdateAutomaticReplayBufferCheckboxes();
		return;
	}

	if (advancedUi) {
		if (outputUi->outputMode->currentIndex() == 0) {
			UpdateSimpleOutStreamDelayEstimate();
		} else {
			UpdateAdvOutStreamDelayEstimate();
		}
	}

	UpdateAutomaticReplayBufferCheckboxes();
}

bool EncoderAvailable(const char *encoder)
{
	const char *val;
	size_t i = 0;

	while (obs_enum_encoder_types(i++, &val)) {
		if (strcmp(val, encoder) == 0) {
			return true;
		}
	}

	return false;
}

static void addSimpleRecordingEncoder(QComboBox *choices, const char *id, const QString &label, const char *value)
{
	if (EncoderAvailable(id)) {
		choices->addItem(label, QString(value));
	}
}

void OBSBasicSettings::FillSimpleRecordingValues()
{
#define ADD_QUALITY(str) \
	outputUi->simpleOutRecQuality->addItem(QTStr("Basic.Settings.Output.Simple.RecordingQuality." str), QString(str));
#define ENCODER_STR(str) QTStr("Basic.Settings.Output.Simple.Encoder." str)

	ADD_QUALITY("Stream");
	ADD_QUALITY("Small");
	ADD_QUALITY("HQ");
	ADD_QUALITY("Lossless");

	outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Software"), QString(SIMPLE_ENCODER_X264));
	outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("SoftwareLowCPU"), QString(SIMPLE_ENCODER_X264_LOWCPU));
	if (EncoderAvailable("obs_qsv11")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.QSV.H264"), QString(SIMPLE_ENCODER_QSV));
	}
	if (EncoderAvailable("obs_qsv11_av1")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.QSV.AV1"),
						       QString(SIMPLE_ENCODER_QSV_AV1));
	}
	addSimpleRecordingEncoder(outputUi->simpleOutRecEncoder, "ffmpeg_nvenc", ENCODER_STR("Hardware.NVENC.H264"),
				  SIMPLE_ENCODER_NVENC);
	if (EncoderAvailable("obs_nvenc_av1_tex")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.NVENC.AV1"),
						       QString(SIMPLE_ENCODER_NVENC_AV1));
	}
#ifdef ENABLE_HEVC
	if (EncoderAvailable("h265_texture_amf")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.AMD.HEVC"),
						       QString(SIMPLE_ENCODER_AMD_HEVC));
	}
	if (EncoderAvailable("ffmpeg_hevc_nvenc")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.NVENC.HEVC"),
						       QString(SIMPLE_ENCODER_NVENC_HEVC));
	}
#endif
	if (EncoderAvailable("h264_texture_amf")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.AMD.H264"), QString(SIMPLE_ENCODER_AMD));
	}
	if (EncoderAvailable("av1_texture_amf")) {
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.AMD.AV1"),
						       QString(SIMPLE_ENCODER_AMD_AV1));
	}
	addSimpleRecordingEncoder(outputUi->simpleOutRecEncoder, "ffmpeg_vaapi_tex", ENCODER_STR("Hardware.VAAPI.H264"),
				  "vaapi");
	if (EncoderAvailable("com.apple.videotoolbox.videoencoder.ave.avc")
#ifndef __aarch64__
	    && os_get_emulation_status() == true
#endif
	)
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.Apple.H264"),
						       QString(SIMPLE_ENCODER_APPLE_H264));
#ifdef ENABLE_HEVC
	if (EncoderAvailable("com.apple.videotoolbox.videoencoder.ave.hevc")
#ifndef __aarch64__
	    && os_get_emulation_status() == true
#endif
	)
		outputUi->simpleOutRecEncoder->addItem(ENCODER_STR("Hardware.Apple.HEVC"),
						       QString(SIMPLE_ENCODER_APPLE_HEVC));
#endif

	if (EncoderAvailable("CoreAudio_AAC") || EncoderAvailable("libfdk_aac") || EncoderAvailable("ffmpeg_aac")) {
		outputUi->simpleOutRecAEncoder->addItem(QTStr("Basic.Settings.Output.Simple.Codec.AAC.Default"), "aac");
	}
	if (EncoderAvailable("ffmpeg_opus")) {
		outputUi->simpleOutRecAEncoder->addItem(QTStr("Basic.Settings.Output.Simple.Codec.Opus"), "opus");
	}

#undef ADD_QUALITY
#undef ENCODER_STR
}

void OBSBasicSettings::FillAudioMonitoringDevices()
{
	QComboBox *cb = audioUi->monitoringDevice;

	auto enum_devices = [](void *param, const char *name, const char *id) {
		QComboBox *cb = (QComboBox *)param;
		cb->addItem(name, id);
		return true;
	};

	cb->addItem(QTStr("Basic.Settings.Advanced.Audio.MonitoringDevice"
			  ".Default"),
		    "default");

	obs_enum_audio_monitoring_devices(enum_devices, cb);
}

void OBSBasicSettings::SimpleRecordingQualityChanged()
{
	QString qual = outputUi->simpleOutRecQuality->currentData().toString();
	bool streamQuality = qual == "Stream";
	bool losslessQuality = !streamQuality && qual == "Lossless";

	bool showEncoder = !streamQuality && !losslessQuality;
	outputUi->simpleOutRecEncoder->setVisible(showEncoder);
	outputUi->simpleOutRecEncoderLabel->setVisible(showEncoder);
	outputUi->simpleOutRecAEncoder->setVisible(showEncoder);
	outputUi->simpleOutRecAEncoderLabel->setVisible(showEncoder);
	outputUi->simpleOutRecFormat->setVisible(!losslessQuality);
	outputUi->simpleOutRecFormatLabel->setVisible(!losslessQuality);

	UpdateMultitrackVideo();
	SimpleRecordingEncoderChanged();
	SimpleReplayBufferChanged();
}

extern const char *get_simple_output_encoder(const char *encoder);

// Only a user selection updates the cached preset. Rebuilding the list
// for a different encoder must not replace an unsaved choice.
void OBSBasicSettings::RememberSimpleStreamingPreset(int index)
{
	if (loading || index < 0) {
		return;
	}
	const QString encoder = outputUi->simpleOutStrEncoder->currentData().toString();
	const QString selectedPreset = outputUi->simpleOutPreset->itemData(index).toString();
	if (encoder == SIMPLE_ENCODER_QSV || encoder == SIMPLE_ENCODER_QSV_AV1) {
		curQSVPreset = selectedPreset;
	} else if (encoder == SIMPLE_ENCODER_NVENC || encoder == SIMPLE_ENCODER_NVENC_HEVC ||
		   encoder == SIMPLE_ENCODER_NVENC_AV1) {
		curNVENCPreset = selectedPreset;
	} else if (encoder == SIMPLE_ENCODER_AMD || encoder == SIMPLE_ENCODER_AMD_HEVC) {
		curAMDPreset = selectedPreset;
	} else if (encoder == SIMPLE_ENCODER_AMD_AV1) {
		curAMDAV1Preset = selectedPreset;
	} else if (encoder == SIMPLE_ENCODER_X264) {
		curPreset = selectedPreset;
	}
}

void OBSBasicSettings::SimpleStreamingEncoderChanged()
{
	QString encoder = outputUi->simpleOutStrEncoder->currentData().toString();
	QString selected_preset;
	const char *defaultPreset = nullptr;
	const QSignalBlocker presetSignals(outputUi->simpleOutPreset);

	outputUi->simpleOutAdvanced->setVisible(true);
	outputUi->simpleOutPresetLabel->setVisible(true);
	outputUi->simpleOutPreset->setVisible(true);
	outputUi->simpleOutPreset->clear();

	// VAAPI has no x264-style preset or custom x264 options.
	if (encoder == "vaapi") {
		outputUi->simpleOutAdvanced->setVisible(false);
		outputUi->simpleOutPreset->setVisible(false);
		outputUi->simpleOutPresetLabel->setVisible(false);
		outputUi->simpleOutCustom->setVisible(false);
		outputUi->simpleOutCustomLabel->setVisible(false);
		return;
	}

	outputUi->simpleOutCustom->setVisible(outputUi->simpleOutAdvanced->isChecked());
	outputUi->simpleOutCustomLabel->setVisible(outputUi->simpleOutAdvanced->isChecked());

	if (encoder == SIMPLE_ENCODER_QSV || encoder == SIMPLE_ENCODER_QSV_AV1) {
		outputUi->simpleOutPreset->addItem("speed", "speed");
		outputUi->simpleOutPreset->addItem("balanced", "balanced");
		outputUi->simpleOutPreset->addItem("quality", "quality");

		defaultPreset = "balanced";
		selected_preset = curQSVPreset;

	} else if (encoder == SIMPLE_ENCODER_NVENC || encoder == SIMPLE_ENCODER_NVENC_HEVC ||
		   encoder == SIMPLE_ENCODER_NVENC_AV1) {

		const char *name = get_simple_output_encoder(QT_TO_UTF8(encoder));
		const bool isFFmpegEncoder = strncmp(name, "ffmpeg_", 7) == 0;
		OBSProperties props = obs_get_encoder_properties(name);

		obs_property_t *p = obs_properties_get(props, isFFmpegEncoder ? "preset2" : "preset");
		size_t num = obs_property_list_item_count(p);
		for (size_t i = 0; i < num; i++) {
			const char *preset_name = obs_property_list_item_name(p, i);
			const char *val = obs_property_list_item_string(p, i);

			outputUi->simpleOutPreset->addItem(QT_UTF8(preset_name), val);
		}

		defaultPreset = "default";
		selected_preset = curNVENCPreset;

	} else if (encoder == SIMPLE_ENCODER_AMD || encoder == SIMPLE_ENCODER_AMD_HEVC) {
		outputUi->simpleOutPreset->addItem("Speed", "speed");
		outputUi->simpleOutPreset->addItem("Balanced", "balanced");
		outputUi->simpleOutPreset->addItem("Quality", "quality");

		defaultPreset = "balanced";
		selected_preset = curAMDPreset;
	} else if (encoder == SIMPLE_ENCODER_APPLE_H264
#ifdef ENABLE_HEVC
		   || encoder == SIMPLE_ENCODER_APPLE_HEVC
#endif
	) {
		outputUi->simpleOutAdvanced->setChecked(false);
		outputUi->simpleOutAdvanced->setVisible(false);
		outputUi->simpleOutPreset->setVisible(false);
		outputUi->simpleOutPresetLabel->setVisible(false);

	} else if (encoder == SIMPLE_ENCODER_AMD_AV1) {
		outputUi->simpleOutPreset->addItem("Speed", "speed");
		outputUi->simpleOutPreset->addItem("Balanced", "balanced");
		outputUi->simpleOutPreset->addItem("Quality", "quality");
		outputUi->simpleOutPreset->addItem("High Quality", "highQuality");

		defaultPreset = "balanced";
		selected_preset = curAMDAV1Preset;
	} else {

#define PRESET_STR(val) QString(Str("Basic.Settings.Output.EncoderPreset." val)).arg(val)
		outputUi->simpleOutPreset->addItem(PRESET_STR("ultrafast"), "ultrafast");
		outputUi->simpleOutPreset->addItem("superfast", "superfast");
		outputUi->simpleOutPreset->addItem(PRESET_STR("veryfast"), "veryfast");
		outputUi->simpleOutPreset->addItem("faster", "faster");
		outputUi->simpleOutPreset->addItem(PRESET_STR("fast"), "fast");
#undef PRESET_STR

		/* Users might have previously selected a preset which is no
		 * longer available in simple mode. Make sure we don't mess
		 * with their setups without them knowing. */
		if (outputUi->simpleOutPreset->findData(curPreset) == -1) {
			outputUi->simpleOutPreset->addItem(curPreset, curPreset);
			QStandardItemModel *model =
				qobject_cast<QStandardItemModel *>(outputUi->simpleOutPreset->model());
			QStandardItem *item = model->item(model->rowCount() - 1);
			item->setEnabled(false);
		}

		defaultPreset = "veryfast";
		selected_preset = curPreset;
	}

	int idx = outputUi->simpleOutPreset->findData(QVariant(selected_preset));
	if (idx == -1) {
		idx = outputUi->simpleOutPreset->findData(QVariant(defaultPreset));
	}

	outputUi->simpleOutPreset->setCurrentIndex(idx);
}

#define ESTIMATE_STR "Basic.Settings.Output.ReplayBuffer.Estimate"
#define ESTIMATE_TOO_LARGE_STR "Basic.Settings.Output.ReplayBuffer.EstimateTooLarge"
#define ESTIMATE_UNKNOWN_STR "Basic.Settings.Output.ReplayBuffer.EstimateUnknown"

void OBSBasicSettings::UpdateAutomaticReplayBufferCheckboxes()
{
	bool state = false;
	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		if (CurrentIsSimpleOutputMode()) {
			state = config_get_bool(main->Config(), "SimpleOutput", "RecRB");
		} else {
			state = config_get_bool(main->Config(), "AdvOut", "RecRB");
		}
	} else {
		switch (outputUi->outputMode->currentIndex()) {
		case 0: {
			const bool lossless = outputUi->simpleOutRecQuality->currentData().toString() == "Lossless";
			state = outputUi->simpleReplayBuf->isChecked();
			outputUi->simpleReplayBuf->setEnabled(!obs_frontend_replay_buffer_active() && !lossless);
			break;
		}
		case 1: {
			state = outputUi->advReplayBuf->isChecked();
			bool customFFmpeg = outputUi->advOutRecType->currentIndex() == 1;
			outputUi->advReplayBuf->setEnabled(!obs_frontend_replay_buffer_active() && !customFFmpeg);
			outputUi->advReplayBufCustomFFmpeg->setVisible(customFFmpeg);
			break;
		}
		}
	}
	ui->replayWhileStreaming->setEnabled(state);
	ui->keepReplayStreamStops->setEnabled(state && ui->replayWhileStreaming->isChecked());
}

void OBSBasicSettings::SimpleReplayBufferChanged()
{
	QString qual = outputUi->simpleOutRecQuality->currentData().toString();
	bool streamQuality = qual == "Stream";
	int abitrate = 0;

	outputUi->simpleRBMegsMax->setVisible(!streamQuality);
	outputUi->simpleRBMegsMaxLabel->setVisible(!streamQuality);

	if (outputUi->simpleOutRecFormat->currentText().compare("flv") == 0 || streamQuality) {
		abitrate = outputUi->simpleOutputABitrate->currentText().toInt();
	} else {
		int delta = outputUi->simpleOutputABitrate->currentText().toInt();
		if (outputUi->simpleOutRecTrack1->isChecked()) {
			abitrate += delta;
		}
		if (outputUi->simpleOutRecTrack2->isChecked()) {
			abitrate += delta;
		}
		if (outputUi->simpleOutRecTrack3->isChecked()) {
			abitrate += delta;
		}
		if (outputUi->simpleOutRecTrack4->isChecked()) {
			abitrate += delta;
		}
		if (outputUi->simpleOutRecTrack5->isChecked()) {
			abitrate += delta;
		}
		if (outputUi->simpleOutRecTrack6->isChecked()) {
			abitrate += delta;
		}
	}

	int vbitrate = outputUi->simpleOutputVBitrate->value();
	int seconds = outputUi->simpleRBSecMax->value();

	// Set maximum to 75% of installed memory
	uint64_t memTotal = os_get_sys_total_size();
	int64_t memMaxMB = memTotal ? static_cast<int64_t>(memTotal * 3 / 4 / 1024 / 1024) : 8192;

	int64_t memMB = int64_t(seconds) * int64_t(vbitrate + abitrate) * 1000 / 8 / 1024 / 1024;
	if (memMB < 1) {
		memMB = 1;
	}

	if (streamQuality) {
		if (memMB <= memMaxMB) {
			SetReplayBufferEstimate(outputUi->simpleRBEstimate,
						QTStr(ESTIMATE_STR).arg(QString::number(int(memMB))), false);
		} else {
			SetReplayBufferEstimate(outputUi->simpleRBEstimate,
						QTStr(ESTIMATE_TOO_LARGE_STR)
							.arg(QString::number(int(memMB)),
							     QString::number(int(memMaxMB))),
						true);
		}
	} else {
		SetReplayBufferEstimate(outputUi->simpleRBEstimate, QTStr(ESTIMATE_UNKNOWN_STR), false);
		outputUi->simpleRBMegsMax->setMaximum(static_cast<int>(memMaxMB));
	}

	UpdateAutomaticReplayBufferCheckboxes();
}

#define TEXT_USE_STREAM_ENC QTStr("Basic.Settings.Output.Adv.Recording.UseStreamEncoder")

void OBSBasicSettings::AdvReplayBufferChanged()
{
	obs_data_t *settings;
	QString encoder = outputUi->advOutRecEncoder->currentText();
	bool useStream = QString::compare(encoder, TEXT_USE_STREAM_ENC) == 0;

	if (useStream && streamEncoderProps) {
		settings = streamEncoderProps->GetSettings();
	} else if (!useStream && recordEncoderProps) {
		settings = recordEncoderProps->GetSettings();
	} else {
		if (useStream) {
			encoder = GetComboData(outputUi->advOutEncoder);
		}
		settings = obs_encoder_defaults(encoder.toUtf8().constData());

		if (!settings) {
			return;
		}

		const OBSProfile &currentProfile = main->GetCurrentProfile();

		const std::filesystem::path jsonFilePath =
			currentProfile.path / std::filesystem::u8path("recordEncoder.json");

		if (!jsonFilePath.empty()) {
			OBSDataAutoRelease saved_settings =
				obs_data_create_from_json_file_safe(jsonFilePath.u8string().c_str(), "bak");
			obs_data_apply(settings, saved_settings);
		}
	}

	int vbitrate = (int)obs_data_get_int(settings, "bitrate");
	const char *rateControl = obs_data_get_string(settings, "rate_control");

	if (!rateControl) {
		rateControl = "";
	}

	bool lossless = strcmp(rateControl, "lossless") == 0 || outputUi->advOutRecType->currentIndex() == 1;
	bool replayBufferEnabled = outputUi->advReplayBuf->isChecked();

	int abitrate = 0;
	if (outputUi->advOutRecTrack1->isChecked()) {
		abitrate += outputUi->advOutTrack1Bitrate->currentText().toInt();
	}
	if (outputUi->advOutRecTrack2->isChecked()) {
		abitrate += outputUi->advOutTrack2Bitrate->currentText().toInt();
	}
	if (outputUi->advOutRecTrack3->isChecked()) {
		abitrate += outputUi->advOutTrack3Bitrate->currentText().toInt();
	}
	if (outputUi->advOutRecTrack4->isChecked()) {
		abitrate += outputUi->advOutTrack4Bitrate->currentText().toInt();
	}
	if (outputUi->advOutRecTrack5->isChecked()) {
		abitrate += outputUi->advOutTrack5Bitrate->currentText().toInt();
	}
	if (outputUi->advOutRecTrack6->isChecked()) {
		abitrate += outputUi->advOutTrack6Bitrate->currentText().toInt();
	}

	int seconds = outputUi->advRBSecMax->value();

	// Set maximum to 75% of installed memory
	uint64_t memTotal = os_get_sys_total_size();
	int64_t memMaxMB = memTotal ? static_cast<int64_t>(memTotal * 3 / 4 / 1024 / 1024) : 8192;

	int64_t memMB = int64_t(seconds) * int64_t(vbitrate + abitrate) * 1000 / 8 / 1024 / 1024;
	if (memMB < 1) {
		memMB = 1;
	}

	bool varRateControl = (astrcmpi(rateControl, "CBR") == 0 || astrcmpi(rateControl, "VBR") == 0 ||
			       astrcmpi(rateControl, "ABR") == 0);
	if (vbitrate == 0) {
		varRateControl = false;
	}

	if (varRateControl) {
		outputUi->advRBMegsMax->setVisible(false);
		outputUi->advRBMegsMaxLabel->setVisible(false);

		if (memMB <= memMaxMB) {
			SetReplayBufferEstimate(outputUi->advRBEstimate,
						QTStr(ESTIMATE_STR).arg(QString::number(int(memMB))), false);
		} else {
			SetReplayBufferEstimate(outputUi->advRBEstimate,
						QTStr(ESTIMATE_TOO_LARGE_STR)
							.arg(QString::number(int(memMB)),
							     QString::number(int(memMaxMB))),
						true);
		}
	} else {
		outputUi->advRBMegsMax->setVisible(true);
		outputUi->advRBMegsMaxLabel->setVisible(true);
		outputUi->advRBMegsMax->setMaximum(static_cast<int>(memMaxMB));
		SetReplayBufferEstimate(outputUi->advRBEstimate, QTStr(ESTIMATE_UNKNOWN_STR), false);
	}

	outputUi->advReplayBufferFrame->setEnabled(!lossless && replayBufferEnabled);
	outputUi->advReplayBuf->setEnabled(!lossless);

	UpdateAutomaticReplayBufferCheckboxes();
}

#define SIMPLE_OUTPUT_WARNING(str) QTStr("Basic.Settings.Output.Simple.Warn." str)

static void DisableIncompatibleSimpleCodecs(QComboBox *cbox, const QString &format)
{
	/* Unlike in advanced mode the available simple mode encoders are
	 * hardcoded, so this check is also a simpler, hardcoded one. */
	QString encoder = cbox->currentData().toString();

	bool currentCompatible = true;
	for (int idx = 0; idx < cbox->count(); idx++) {
		QString encName = cbox->itemData(idx).toString();
		QString codec;

		/* Simple mode does not expose audio encoder variants directly,
		 * so we have to simply set the codec to the internal name. */
		if (encName == "opus" || encName == "aac") {
			codec = encName;
		} else {
			const char *encoder_id = get_simple_output_encoder(QT_TO_UTF8(encName));
			codec = obs_get_encoder_codec(encoder_id);
		}

		QStandardItemModel *model = dynamic_cast<QStandardItemModel *>(cbox->model());
		QStandardItem *item = model->item(idx);

		if (ContainerSupportsCodec(format.toStdString(), codec.toStdString())) {
			item->setFlags(Qt::ItemIsSelectable | Qt::ItemIsEnabled);
		} else {
			if (encoder == encName) {
				currentCompatible = false;
			}

			item->setFlags(Qt::NoItemFlags);
		}
	}

	if (!currentCompatible) {
		cbox->setCurrentIndex(-1);
	}
}

static void DisableIncompatibleSimpleContainer(QComboBox *cbox, const QString &currentFormat, const QString &vEncoder,
					       const QString &aEncoder)
{
	/* Similar to above, but works in reverse to disable incompatible formats
	 * based on the encoder selection. */
	string vCodec = obs_get_encoder_codec(get_simple_output_encoder(QT_TO_UTF8(vEncoder)));
	string aCodec = aEncoder.toStdString();

	bool currentCompatible = true;
	for (int idx = 0; idx < cbox->count(); idx++) {
		QString format = cbox->itemData(idx).toString();
		string formatStr = format.toStdString();

		QStandardItemModel *model = dynamic_cast<QStandardItemModel *>(cbox->model());
		QStandardItem *item = model->item(idx);

		if (ContainerSupportsCodec(formatStr, vCodec) && ContainerSupportsCodec(formatStr, aCodec)) {
			item->setFlags(Qt::ItemIsSelectable | Qt::ItemIsEnabled);
		} else {
			if (format == currentFormat) {
				currentCompatible = false;
			}

			item->setFlags(Qt::NoItemFlags);
		}
	}

	if (!currentCompatible) {
		cbox->setCurrentIndex(-1);
	}
}

void OBSBasicSettings::SimpleRecordingEncoderChanged()
{
	if (!tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output)) {
		return;
	}

	QString qual = outputUi->simpleOutRecQuality->currentData().toString();
	QString warning;
	bool enforceBitrate = !CurrentIgnoreRecommended();
	OBSService service = GetStream1Service();

	delete simpleOutRecWarning;

	if (enforceBitrate && service) {
		OBSDataAutoRelease videoSettings = obs_data_create();
		OBSDataAutoRelease audioSettings = obs_data_create();
		int oldVBitrate = outputUi->simpleOutputVBitrate->value();
		int oldABitrate = outputUi->simpleOutputABitrate->currentText().toInt();
		obs_data_set_int(videoSettings, "bitrate", oldVBitrate);
		obs_data_set_int(audioSettings, "bitrate", oldABitrate);

		obs_service_apply_encoder_settings(service, videoSettings, audioSettings);

		int newVBitrate = static_cast<int>(obs_data_get_int(videoSettings, "bitrate"));
		int newABitrate = static_cast<int>(obs_data_get_int(audioSettings, "bitrate"));

		if (newVBitrate < oldVBitrate) {
			warning = SIMPLE_OUTPUT_WARNING("VideoBitrate").arg(newVBitrate);
		}
		if (newABitrate < oldABitrate) {
			if (!warning.isEmpty()) {
				warning += "\n\n";
			}
			warning += SIMPLE_OUTPUT_WARNING("AudioBitrate").arg(newABitrate);
		}
	}

	QString format = outputUi->simpleOutRecFormat->currentData().toString();
	/* Set tooltip if available */
	QString tooltip = QTStr(QT_TO_UTF8(("Basic.Settings.Output.Format.TT." + format)));

	if (!tooltip.startsWith("Basic.Settings.Output")) {
		outputUi->simpleOutRecFormat->setToolTip(tooltip);
	} else {
		outputUi->simpleOutRecFormat->setToolTip(nullptr);
	}

	if (qual == "Lossless") {
		if (!warning.isEmpty()) {
			warning += "\n\n";
		}
		warning += SIMPLE_OUTPUT_WARNING("Lossless");
		warning += "\n\n";
		warning += SIMPLE_OUTPUT_WARNING("Encoder");

	} else if (qual != "Stream") {
		QString enc = outputUi->simpleOutRecEncoder->currentData().toString();
		QString streamEnc = outputUi->simpleOutStrEncoder->currentData().toString();
		bool x264RecEnc = (enc == SIMPLE_ENCODER_X264 || enc == SIMPLE_ENCODER_X264_LOWCPU);

		if (streamEnc == SIMPLE_ENCODER_X264 && x264RecEnc) {
			if (!warning.isEmpty()) {
				warning += "\n\n";
			}
			warning += SIMPLE_OUTPUT_WARNING("Encoder");
		}

		/* Prevent function being called recursively if changes happen. */
		outputUi->simpleOutRecEncoder->blockSignals(true);
		outputUi->simpleOutRecAEncoder->blockSignals(true);
		DisableIncompatibleSimpleCodecs(outputUi->simpleOutRecEncoder, format);
		DisableIncompatibleSimpleCodecs(outputUi->simpleOutRecAEncoder, format);
		outputUi->simpleOutRecAEncoder->blockSignals(false);
		outputUi->simpleOutRecEncoder->blockSignals(false);

		if (outputUi->simpleOutRecEncoder->currentIndex() == -1 ||
		    outputUi->simpleOutRecAEncoder->currentIndex() == -1) {
			if (!warning.isEmpty()) {
				warning += "\n\n";
			}
			warning += QTStr("OutputWarnings.CodecIncompatible");
		}
	} else {
		/* When using stream encoders do the reverse; Disable containers that are incompatible. */
		QString streamEnc = outputUi->simpleOutStrEncoder->currentData().toString();
		QString streamAEnc = outputUi->simpleOutStrAEncoder->currentData().toString();

		outputUi->simpleOutRecFormat->blockSignals(true);
		DisableIncompatibleSimpleContainer(outputUi->simpleOutRecFormat, format, streamEnc, streamAEnc);
		outputUi->simpleOutRecFormat->blockSignals(false);

		if (outputUi->simpleOutRecFormat->currentIndex() == -1) {
			if (!warning.isEmpty()) {
				warning += "\n\n";
			}
			warning += SIMPLE_OUTPUT_WARNING("IncompatibleContainer");
		}

		if (!warning.isEmpty()) {
			warning += "\n\n";
		}
		warning += SIMPLE_OUTPUT_WARNING("CannotPause");
	}

	if (qual != "Lossless" && (format == "mp4" || format == "mov")) {
		if (!warning.isEmpty()) {
			warning += "\n\n";
		}
		warning += QTStr("OutputWarnings.MP4Recording");
	}
	UpdateAutoRemuxText();

	if (qual == "Stream") {
		outputUi->simpleRecTrackWidget->setCurrentWidget(outputUi->simpleFlvTracks);
	} else if (qual == "Lossless") {
		outputUi->simpleRecTrackWidget->setCurrentWidget(outputUi->simpleRecTracks);
	} else {
		if (format == "flv") {
			outputUi->simpleRecTrackWidget->setCurrentWidget(outputUi->simpleFlvTracks);
		} else {
			outputUi->simpleRecTrackWidget->setCurrentWidget(outputUi->simpleRecTracks);
		}
	}

	if (warning.isEmpty()) {
		return;
	}

	simpleOutRecWarning = new QLabel(warning, this);
	simpleOutRecWarning->setProperty("class", "text-warning");
	simpleOutRecWarning->setWordWrap(true);
	outputUi->simpleOutInfoLayout->addWidget(simpleOutRecWarning);
}

void OBSBasicSettings::SurroundWarning(int idx)
{
	if (idx == lastChannelSetupIdx || idx == -1) {
		return;
	}

	if (loading) {
		lastChannelSetupIdx = idx;
		return;
	}

	QString speakerLayoutQstr = audioUi->channelSetup->itemText(idx);
	bool surround = IsSurround(QT_TO_UTF8(speakerLayoutQstr));

	QString lastQstr = audioUi->channelSetup->itemText(lastChannelSetupIdx);
	bool wasSurround = IsSurround(QT_TO_UTF8(lastQstr));

	if (surround && !wasSurround) {
		QMessageBox::StandardButton button;

		QString warningString = QTStr("Basic.Settings.ProgramRestart") + QStringLiteral("\n\n") +
					QTStr(MULTI_CHANNEL_WARNING) + QStringLiteral("\n\n") +
					QTStr(MULTI_CHANNEL_WARNING ".Confirm");

		button = OBSMessageBox::question(this, QTStr(MULTI_CHANNEL_WARNING ".Title"), warningString);

		if (button == QMessageBox::No) {
			QMetaObject::invokeMethod(audioUi->channelSetup, &QComboBox::setCurrentIndex,
						  Qt::QueuedConnection, lastChannelSetupIdx);
			return;
		}
	}

	lastChannelSetupIdx = idx;
}

#define LL_BUFFERING_WARNING "Basic.Settings.Audio.LowLatencyBufferingWarning"

void OBSBasicSettings::UpdateAudioWarnings()
{
	QString speakerLayoutQstr = audioUi->channelSetup->currentText();
	bool surround = IsSurround(QT_TO_UTF8(speakerLayoutQstr));
	bool lowBufferingActive = audioUi->lowLatencyBuffering->isChecked();

	QString text;

	if (surround) {
		text = QTStr(MULTI_CHANNEL_WARNING ".Enabled") + QStringLiteral("\n\n") + QTStr(MULTI_CHANNEL_WARNING);
	}

	if (lowBufferingActive) {
		if (!text.isEmpty()) {
			text += QStringLiteral("\n\n");
		}

		text += QTStr(LL_BUFFERING_WARNING ".Enabled") + QStringLiteral("\n\n") + QTStr(LL_BUFFERING_WARNING);
	}

	audioUi->audioMsg_2->setText(text);
	audioUi->audioMsg_2->setVisible(!text.isEmpty());
}

void OBSBasicSettings::LowLatencyBufferingChanged(bool checked)
{
	if (checked) {
		QString warningStr =
			QTStr(LL_BUFFERING_WARNING) + QStringLiteral("\n\n") + QTStr(LL_BUFFERING_WARNING ".Confirm");

		auto button = OBSMessageBox::question(this, QTStr(LL_BUFFERING_WARNING ".Title"), warningStr);

		if (button == QMessageBox::No) {
			QMetaObject::invokeMethod(audioUi->lowLatencyBuffering, &QCheckBox::setChecked,
						  Qt::QueuedConnection, false);
			return;
		}
	}

	QMetaObject::invokeMethod(this, &OBSBasicSettings::UpdateAudioWarnings, Qt::QueuedConnection);
	QMetaObject::invokeMethod(this, &OBSBasicSettings::AudioChangedRestart);
}

void OBSBasicSettings::SimpleRecordingQualityLosslessWarning(int idx)
{
	if (idx == lastSimpleRecQualityIdx || idx == -1) {
		return;
	}

	QString qual = outputUi->simpleOutRecQuality->itemData(idx).toString();

	if (loading) {
		lastSimpleRecQualityIdx = idx;
		return;
	}

	if (qual == "Lossless") {
		QMessageBox::StandardButton button;

		QString warningString =
			SIMPLE_OUTPUT_WARNING("Lossless") + QString("\n\n") + SIMPLE_OUTPUT_WARNING("Lossless.Msg");

		button = OBSMessageBox::question(this, SIMPLE_OUTPUT_WARNING("Lossless.Title"), warningString);

		if (button == QMessageBox::No) {
			QMetaObject::invokeMethod(outputUi->simpleOutRecQuality, &QComboBox::setCurrentIndex,
						  Qt::QueuedConnection, lastSimpleRecQualityIdx);
			return;
		}
	}

	lastSimpleRecQualityIdx = idx;
}

void OBSBasicSettings::DisableOSXVSyncClicked()
{
#ifdef OBS_SETTINGS_MACOS_VSYNC
	if (!loading) {
		bool disable = advancedUi->disableOSXVSync->isChecked();
		advancedUi->resetOSXVSync->setEnabled(disable);
	}
#endif
}

QIcon OBSBasicSettings::GetGeneralIcon() const
{
	return generalIcon;
}

QIcon OBSBasicSettings::GetAppearanceIcon() const
{
	return appearanceIcon;
}

QIcon OBSBasicSettings::GetStreamIcon() const
{
	return streamIcon;
}

QIcon OBSBasicSettings::GetOutputIcon() const
{
	return outputIcon;
}

QIcon OBSBasicSettings::GetAudioIcon() const
{
	return audioIcon;
}

QIcon OBSBasicSettings::GetVideoIcon() const
{
	return videoIcon;
}

QIcon OBSBasicSettings::GetHotkeysIcon() const
{
	return hotkeysIcon;
}

QIcon OBSBasicSettings::GetAccessibilityIcon() const
{
	return accessibilityIcon;
}

QIcon OBSBasicSettings::GetAdvancedIcon() const
{
	return advancedIcon;
}

void OBSBasicSettings::SetGeneralIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::GENERAL)->setIcon(icon);
}

void OBSBasicSettings::SetAppearanceIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::APPEARANCE)->setIcon(icon);
}

void OBSBasicSettings::SetStreamIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::STREAM)->setIcon(icon);
}

void OBSBasicSettings::SetOutputIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::OUTPUT)->setIcon(icon);
}

void OBSBasicSettings::SetAudioIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::AUDIO)->setIcon(icon);
}

void OBSBasicSettings::SetVideoIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::VIDEO)->setIcon(icon);
}

void OBSBasicSettings::SetHotkeysIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::HOTKEYS)->setIcon(icon);
}

void OBSBasicSettings::SetAccessibilityIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::ACCESSIBILITY)->setIcon(icon);
}

void OBSBasicSettings::SetAdvancedIcon(const QIcon &icon)
{
	ui->listWidget->item(Pages::ADVANCED)->setIcon(icon);
}

int OBSBasicSettings::CurrentFLVTrack()
{
	if (outputUi->flvTrack1->isChecked()) {
		return 1;
	} else if (outputUi->flvTrack2->isChecked()) {
		return 2;
	} else if (outputUi->flvTrack3->isChecked()) {
		return 3;
	} else if (outputUi->flvTrack4->isChecked()) {
		return 4;
	} else if (outputUi->flvTrack5->isChecked()) {
		return 5;
	} else if (outputUi->flvTrack6->isChecked()) {
		return 6;
	}

	return 0;
}

int OBSBasicSettings::SimpleOutGetSelectedAudioTracks()
{
	int tracks = (outputUi->simpleOutRecTrack1->isChecked() ? (1 << 0) : 0) |
		     (outputUi->simpleOutRecTrack2->isChecked() ? (1 << 1) : 0) |
		     (outputUi->simpleOutRecTrack3->isChecked() ? (1 << 2) : 0) |
		     (outputUi->simpleOutRecTrack4->isChecked() ? (1 << 3) : 0) |
		     (outputUi->simpleOutRecTrack5->isChecked() ? (1 << 4) : 0) |
		     (outputUi->simpleOutRecTrack6->isChecked() ? (1 << 5) : 0);
	return tracks;
}

int OBSBasicSettings::AdvOutGetSelectedAudioTracks()
{
	int tracks = (outputUi->advOutRecTrack1->isChecked() ? (1 << 0) : 0) |
		     (outputUi->advOutRecTrack2->isChecked() ? (1 << 1) : 0) |
		     (outputUi->advOutRecTrack3->isChecked() ? (1 << 2) : 0) |
		     (outputUi->advOutRecTrack4->isChecked() ? (1 << 3) : 0) |
		     (outputUi->advOutRecTrack5->isChecked() ? (1 << 4) : 0) |
		     (outputUi->advOutRecTrack6->isChecked() ? (1 << 5) : 0);
	return tracks;
}

int OBSBasicSettings::AdvOutGetStreamingSelectedAudioTracks()
{
	int tracks = (outputUi->advOutMultiTrack1->isChecked() ? (1 << 0) : 0) |
		     (outputUi->advOutMultiTrack2->isChecked() ? (1 << 1) : 0) |
		     (outputUi->advOutMultiTrack3->isChecked() ? (1 << 2) : 0) |
		     (outputUi->advOutMultiTrack4->isChecked() ? (1 << 3) : 0) |
		     (outputUi->advOutMultiTrack5->isChecked() ? (1 << 4) : 0) |
		     (outputUi->advOutMultiTrack6->isChecked() ? (1 << 5) : 0);
	return tracks;
}

/* Using setEditable(true) on a QComboBox when there's a custom style in use
 * does not work properly, so instead completely recreate the widget, which
 * seems to work fine. */
void OBSBasicSettings::RecreateOutputResolutionWidget()
{
	QSizePolicy sizePolicy = ui->outputResolution->sizePolicy();
	bool changed = WidgetChanged(ui->outputResolution);

	delete ui->outputResolution;
	ui->outputResolution = new QComboBox(ui->videoPage);
	ui->outputResolution->setObjectName(QString::fromUtf8("outputResolution"));
	ui->outputResolution->setSizePolicy(sizePolicy);
	ui->outputResolution->setEditable(true);
	ui->outputResolution->setProperty("changed", changed);
	ui->outputResLabel->setBuddy(ui->outputResolution);

	ui->outputResLayout->insertWidget(0, ui->outputResolution);

	QWidget::setTabOrder(ui->baseResolution, ui->outputResolution);
	QWidget::setTabOrder(ui->outputResolution, ui->downscaleFilter);

	HookWidget(ui->outputResolution, CBEDIT_CHANGED, VIDEO_RES);

	connect(ui->outputResolution, &QComboBox::editTextChanged, this,
		&OBSBasicSettings::on_outputResolution_editTextChanged);

	ui->outputResolution->lineEdit()->setValidator(ui->baseResolution->lineEdit()->validator());
}

void OBSBasicSettings::UpdateAdvNetworkGroup()
{
	if (!advancedUi) {
		return;
	}

	bool enabled = CurrentProtocol().contains("RTMP");

	advancedUi->advNetworkDisabled->setVisible(!enabled);

	advancedUi->bindToIPLabel->setVisible(enabled);
	advancedUi->bindToIP->setVisible(enabled);
	advancedUi->dynBitrate->setVisible(enabled);
	advancedUi->ipFamilyLabel->setVisible(enabled);
	advancedUi->ipFamily->setVisible(enabled);
#ifdef OBS_SETTINGS_WINDOWS
	advancedUi->enableNewSocketLoop->setVisible(enabled);
	advancedUi->enableLowLatencyMode->setVisible(enabled);
#endif
}

void OBSBasicSettings::UpdateMultitrackVideo()
{
	const bool streamInitialized = tabInitState.IsInitialized(SettingsTabPolicy::Tab::Stream);
	const bool outputInitialized = tabInitState.IsInitialized(SettingsTabPolicy::Tab::Output);
	if (!streamInitialized && !outputInitialized) {
		return;
	}

	auto update_simple_output_settings = [&](bool mtv_enabled) {
		auto recording_uses_stream_encoder = outputUi->simpleOutRecQuality->currentData().toString() ==
						     "Stream";
		mtv_enabled = mtv_enabled && !recording_uses_stream_encoder;

		outputUi->simpleOutputVBitrateLabel->setDisabled(mtv_enabled);
		outputUi->simpleOutputVBitrate->setDisabled(mtv_enabled);

		outputUi->simpleOutputABitrateLabel->setDisabled(mtv_enabled);
		outputUi->simpleOutputABitrate->setDisabled(mtv_enabled);

		outputUi->simpleOutStrEncoderLabel->setDisabled(mtv_enabled);
		outputUi->simpleOutStrEncoder->setDisabled(mtv_enabled);

		outputUi->simpleOutPresetLabel->setDisabled(mtv_enabled);
		outputUi->simpleOutPreset->setDisabled(mtv_enabled);

		outputUi->simpleOutCustomLabel->setDisabled(mtv_enabled);
		outputUi->simpleOutCustom->setDisabled(mtv_enabled);

		outputUi->simpleOutStrAEncoderLabel->setDisabled(mtv_enabled);
		outputUi->simpleOutStrAEncoder->setDisabled(mtv_enabled);
	};

	auto update_advanced_output_settings = [&](bool mtv_enabled) {
		auto recording_uses_stream_video_encoder = outputUi->advOutRecEncoder->currentText() ==
							   TEXT_USE_STREAM_ENC;
		auto recording_uses_stream_audio_encoder = outputUi->advOutRecAEncoder->currentData() == "none";
		auto disable_video = mtv_enabled && !recording_uses_stream_video_encoder;
		auto disable_audio = mtv_enabled && !recording_uses_stream_audio_encoder;

		outputUi->advOutAEncLabel->setDisabled(disable_audio);
		outputUi->advOutAEncoder->setDisabled(disable_audio);

		outputUi->advOutEncLabel->setDisabled(disable_video);
		outputUi->advOutEncoder->setDisabled(disable_video);

		outputUi->advOutUseRescale->setDisabled(disable_video);
		RescaleBoxes rescaleBoxes{outputUi->advOutRescaleFilter, outputUi->advOutRescale};
		output_rescale_ops rescaleOps = RescaleOps(&rescaleBoxes);
		output_rescale_set_locked(&rescaleOps, disable_video);

		if (streamEncoderProps) {
			streamEncoderProps->SetDisabled(disable_video);
		}
	};

	auto update_advanced_output_audio_tracks = [&](bool mtv_enabled) {
		auto vod_track_enabled = vodTrackCheckbox && vodTrackCheckbox->isChecked();

		auto vod_track_idx_enabled = [&](size_t idx) {
			return vod_track_enabled && vodTrack[idx - 1] && vodTrack[idx - 1]->isChecked();
		};

		auto track1_warning_visible = mtv_enabled &&
					      (outputUi->advOutTrack1->isChecked() || vod_track_idx_enabled(1));
		auto track1_disabled = track1_warning_visible && !outputUi->advOutRecTrack1->isChecked();
		outputUi->advOutTrack1BitrateLabel->setDisabled(track1_disabled);
		outputUi->advOutTrack1Bitrate->setDisabled(track1_disabled);

		auto track2_warning_visible = mtv_enabled &&
					      (outputUi->advOutTrack2->isChecked() || vod_track_idx_enabled(2));
		auto track2_disabled = track2_warning_visible && !outputUi->advOutRecTrack2->isChecked();
		outputUi->advOutTrack2BitrateLabel->setDisabled(track2_disabled);
		outputUi->advOutTrack2Bitrate->setDisabled(track2_disabled);

		auto track3_warning_visible = mtv_enabled &&
					      (outputUi->advOutTrack3->isChecked() || vod_track_idx_enabled(3));
		auto track3_disabled = track3_warning_visible && !outputUi->advOutRecTrack3->isChecked();
		outputUi->advOutTrack3BitrateLabel->setDisabled(track3_disabled);
		outputUi->advOutTrack3Bitrate->setDisabled(track3_disabled);

		auto track4_warning_visible = mtv_enabled &&
					      (outputUi->advOutTrack4->isChecked() || vod_track_idx_enabled(4));
		auto track4_disabled = track4_warning_visible && !outputUi->advOutRecTrack4->isChecked();
		outputUi->advOutTrack4BitrateLabel->setDisabled(track4_disabled);
		outputUi->advOutTrack4Bitrate->setDisabled(track4_disabled);

		auto track5_warning_visible = mtv_enabled &&
					      (outputUi->advOutTrack5->isChecked() || vod_track_idx_enabled(5));
		auto track5_disabled = track5_warning_visible && !outputUi->advOutRecTrack5->isChecked();
		outputUi->advOutTrack5BitrateLabel->setDisabled(track5_disabled);
		outputUi->advOutTrack5Bitrate->setDisabled(track5_disabled);

		auto track6_warning_visible = mtv_enabled &&
					      (outputUi->advOutTrack6->isChecked() || vod_track_idx_enabled(6));
		auto track6_disabled = track6_warning_visible && !outputUi->advOutRecTrack6->isChecked();
		outputUi->advOutTrack6BitrateLabel->setDisabled(track6_disabled);
		outputUi->advOutTrack6Bitrate->setDisabled(track6_disabled);
	};

	if (!streamInitialized) {
		bool available = CurrentProtocol().startsWith("RTMP");
		bool mtv_enabled = false;
		if (available) {
			if (!CurrentIsCustomService()) {
				obs_service_t *service_obj = main->GetService();
				OBSDataAutoRelease settings = service_obj ? obs_service_get_settings(service_obj)
									  : nullptr;
				available = settings &&
					    obs_data_has_user_value(settings, "multitrack_video_configuration_url");
			}
			mtv_enabled = available && config_get_bool(main->Config(), "Stream1", "EnableMultitrackVideo");
		}

		outputUi->multitrackVideoNoticeBox->setVisible(mtv_enabled);
		if (mtv_enabled) {
			auto multitrack_video_name = QTStr("Basic.Settings.Stream.MultitrackVideoLabel");
			obs_service_t *service_obj = main->GetService();
			OBSDataAutoRelease settings = service_obj ? obs_service_get_settings(service_obj) : nullptr;
			if (settings && obs_data_has_user_value(settings, "multitrack_video_name")) {
				multitrack_video_name = obs_data_get_string(settings, "multitrack_video_name");
			}
			auto disabled_text = QTStr("Basic.Settings.MultitrackVideoDisabledSettings")
						     .arg(CurrentServiceName(), multitrack_video_name);
			outputUi->multitrackVideoNotice->setText(disabled_text);
		}
		update_simple_output_settings(mtv_enabled);
		update_advanced_output_settings(mtv_enabled);
		update_advanced_output_audio_tracks(mtv_enabled);
		return;
	}

	// Technically, it should currently be safe to toggle multitrackVideo
	// while not streaming (recording should be irrelevant), but practically
	// output settings aren't currently being tracked with that degree of
	// flexibility, so just disable everything while outputs are active.
	auto toggle_available = !main->Active();

	// FIXME: protocol is not updated properly for WHIP; what do?
	auto available = protocol.startsWith("RTMP");

	if (available && !IsCustomService()) {
		OBSDataAutoRelease settings = obs_data_create();
		obs_data_set_string(settings, "service", QT_TO_UTF8(streamUi->service->currentText()));
		OBSServiceAutoRelease temp_service =
			obs_service_create_private("rtmp_common", "auto config query service", settings);
		settings = obs_service_get_settings(temp_service);
		available = obs_data_has_user_value(settings, "multitrack_video_configuration_url");
		if (!available && streamUi->enableMultitrackVideo->isChecked()) {
			streamUi->enableMultitrackVideo->setChecked(false);
		}
	}

	streamUi->multitrackVideoGroupBox->setVisible(available);

	streamUi->enableMultitrackVideo->setEnabled(toggle_available);

	streamUi->multitrackVideoMaximumAggregateBitrateLabel->setEnabled(toggle_available &&
									  streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoMaximumAggregateBitrateAuto->setEnabled(toggle_available &&
									 streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoMaximumAggregateBitrate->setEnabled(
		toggle_available && streamUi->enableMultitrackVideo->isChecked() &&
		!streamUi->multitrackVideoMaximumAggregateBitrateAuto->isChecked());

	streamUi->multitrackVideoMaximumVideoTracksLabel->setEnabled(toggle_available &&
								     streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoMaximumVideoTracksAuto->setEnabled(toggle_available &&
								    streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoMaximumVideoTracks->setEnabled(
		toggle_available && streamUi->enableMultitrackVideo->isChecked() &&
		!streamUi->multitrackVideoMaximumVideoTracksAuto->isChecked());
	streamUi->multitrackVideoAdditionalCanvas->setEnabled(toggle_available &&
							      streamUi->enableMultitrackVideo->isChecked());

	streamUi->multitrackVideoStreamDumpEnable->setVisible(available && IsCustomService());
	streamUi->multitrackVideoConfigOverrideEnable->setVisible(available && IsCustomService());
	streamUi->multitrackVideoConfigOverrideLabel->setVisible(available && IsCustomService());
	streamUi->multitrackVideoConfigOverride->setVisible(available && IsCustomService());

	streamUi->multitrackVideoStreamDumpEnable->setEnabled(toggle_available &&
							      streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoDisableBFrames->setEnabled(toggle_available &&
							    streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoDisableLookahead->setEnabled(toggle_available &&
							      streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoPresetLabel->setEnabled(toggle_available &&
							 streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoPreset->setEnabled(toggle_available && streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoTuneLabel->setEnabled(toggle_available &&
						       streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoTune->setEnabled(toggle_available && streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoDisableBFrames->setToolTip(
		QTStr("Basic.Settings.Stream.MultitrackVideoDisableBFrames.ToolTip"));
	streamUi->multitrackVideoDisableLookahead->setToolTip(
		QTStr("Basic.Settings.Stream.MultitrackVideoDisableLookahead.ToolTip"));
	streamUi->multitrackVideoPreset->setToolTip(QTStr("Basic.Settings.Stream.MultitrackVideoPreset.ToolTip"));
	streamUi->multitrackVideoTune->setToolTip(QTStr("Basic.Settings.Stream.MultitrackVideoTune.ToolTip"));
	streamUi->multitrackVideoPreviewLadder->setEnabled(toggle_available &&
							   streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoPreviewLadder->setToolTip(
		QTStr("Basic.Settings.Stream.MultitrackVideoPreviewLadder.ToolTip"));
	UpdateMultitrackVideoLadderStale();
	streamUi->multitrackVideoConfigOverrideEnable->setEnabled(toggle_available &&
								  streamUi->enableMultitrackVideo->isChecked());
	streamUi->multitrackVideoConfigOverrideLabel->setEnabled(
		toggle_available && streamUi->enableMultitrackVideo->isChecked() &&
		streamUi->multitrackVideoConfigOverrideEnable->isChecked());
	streamUi->multitrackVideoConfigOverride->setEnabled(toggle_available &&
							    streamUi->enableMultitrackVideo->isChecked() &&
							    streamUi->multitrackVideoConfigOverrideEnable->isChecked());

	if (available) {
		OBSDataAutoRelease settings;
		{
			auto service_name = streamUi->service->currentText();
			auto custom_server = streamUi->customServer->text().trimmed();

			OBSProperties props = obs_get_service_properties("rtmp_common");
			obs_property_t *service = obs_properties_get(props, "service");

			settings = obs_data_create();

			obs_data_set_string(settings, "service", QT_TO_UTF8(service_name));
			obs_property_modified(service, settings);
		}

		auto multitrack_video_name = QTStr("Basic.Settings.Stream.MultitrackVideoLabel");
		if (obs_data_has_user_value(settings, "multitrack_video_name")) {
			multitrack_video_name = obs_data_get_string(settings, "multitrack_video_name");
		}

		streamUi->enableMultitrackVideo->setText(
			QTStr("Basic.Settings.Stream.EnableMultitrackVideo").arg(multitrack_video_name));

		if (obs_data_has_user_value(settings, "multitrack_video_disclaimer")) {
			streamUi->multitrackVideoInfo->setVisible(true);
			streamUi->multitrackVideoInfo->setText(
				obs_data_get_string(settings, "multitrack_video_disclaimer"));
		} else {
			streamUi->multitrackVideoInfo->setText(
				QTStr("MultitrackVideo.Info")
					.arg(multitrack_video_name, streamUi->service->currentText()));
		}

		auto disabled_text = QTStr("Basic.Settings.MultitrackVideoDisabledSettings")
					     .arg(streamUi->service->currentText(), multitrack_video_name);

		if (outputInitialized) {
			auto mtv_enabled = streamUi->enableMultitrackVideo->isChecked();
			outputUi->multitrackVideoNotice->setText(disabled_text);
			outputUi->multitrackVideoNoticeBox->setVisible(mtv_enabled);
			update_simple_output_settings(mtv_enabled);
			update_advanced_output_settings(mtv_enabled);
			update_advanced_output_audio_tracks(mtv_enabled);
		}
	} else {
		if (outputInitialized) {
			outputUi->multitrackVideoNoticeBox->setVisible(false);
			update_simple_output_settings(false);
			update_advanced_output_settings(false);
			update_advanced_output_audio_tracks(false);
		}
	}
}

void OBSBasicSettings::SimpleStreamAudioEncoderChanged()
{
	PopulateSimpleBitrates(outputUi->simpleOutputABitrate,
			       outputUi->simpleOutStrAEncoder->currentData().toString() == "opus");

	if (IsSurround(QT_TO_UTF8(CurrentSpeakerLayout()))) {
		return;
	}

	RestrictResetBitrates({outputUi->simpleOutputABitrate}, 320);
}

void OBSBasicSettings::AdvAudioEncodersChanged()
{
	QString streamEncoder = outputUi->advOutAEncoder->currentData().toString();
	QString recEncoder = outputUi->advOutRecAEncoder->currentData().toString();

	if (recEncoder == "none") {
		recEncoder = streamEncoder;
	}

	PopulateAdvancedBitrates({outputUi->advOutTrack1Bitrate, outputUi->advOutTrack2Bitrate,
				  outputUi->advOutTrack3Bitrate, outputUi->advOutTrack4Bitrate,
				  outputUi->advOutTrack5Bitrate, outputUi->advOutTrack6Bitrate},
				 QT_TO_UTF8(streamEncoder), QT_TO_UTF8(recEncoder));

	if (IsSurround(QT_TO_UTF8(CurrentSpeakerLayout()))) {
		return;
	}

	RestrictResetBitrates({outputUi->advOutTrack1Bitrate, outputUi->advOutTrack2Bitrate,
			       outputUi->advOutTrack3Bitrate, outputUi->advOutTrack4Bitrate,
			       outputUi->advOutTrack5Bitrate, outputUi->advOutTrack6Bitrate},
			      320);
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef COMBO_CHANGED
#undef EDIT_CHANGED
#undef CBEDIT_CHANGED
#undef CHECK_CHANGED
#undef GROUP_CHANGED
#undef SCROLL_CHANGED
#undef DSCROLL_CHANGED
#undef TEXT_CHANGED
#undef SLIDER_CHANGED
#undef GENERAL_CHANGED
#undef STREAM1_CHANGED
#undef OUTPUTS_CHANGED
#undef AUDIO_RESTART
#undef AUDIO_CHANGED
#undef VIDEO_RES
#undef VIDEO_CHANGED
#undef A11Y_CHANGED
#undef APPEAR_CHANGED
#undef ADV_CHANGED
#undef ADV_RESTART
#undef CS_PARTIAL_STR
#undef CS_FULL_STR
#undef CS_SRGB_STR
#undef CS_709_STR
#undef CS_601_STR
#undef CS_2100PQ_STR
#undef CS_2100HLG_STR
#undef CF_NV12_STR
#undef CF_I420_STR
#undef CF_I444_STR
#undef CF_P010_STR
#undef CF_I010_STR
#undef CF_P216_STR
#undef CF_P416_STR
#undef CF_BGRA_STR
#undef AV_FORMAT_DEFAULT_STR
#undef AUDIO_STR
#undef VIDEO_STR
#undef AV_ENCODER_DEFAULT_STR
#undef AV_ENCODER_DISABLE_STR
#undef NBSP
#undef MINOR_SEPARATOR
#undef DEFAULT_CONTAINER_STR
#undef INVALID_RES_STR
#undef MULTI_CHANNEL_WARNING
#undef ESTIMATE_STR
#undef ESTIMATE_TOO_LARGE_STR
#undef ESTIMATE_UNKNOWN_STR
#undef TEXT_USE_STREAM_ENC
#undef SIMPLE_OUTPUT_WARNING
#undef LL_BUFFERING_WARNING
