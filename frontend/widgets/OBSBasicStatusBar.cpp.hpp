#include "frontend/build/frontend-widgets.pch.hpp"

static constexpr int bitrateUpdateSeconds = 2;
static constexpr int congestionUpdateSeconds = 4;
static constexpr float excellentThreshold = 0.0f;
static constexpr float goodThreshold = 0.3333f;
static constexpr float mediocreThreshold = 0.6667f;
static constexpr float badThreshold = 1.0f;

OBSBasicStatusBar::OBSBasicStatusBar(QWidget *parent)
	: QStatusBar(parent),
	  excellentPixmap(QIcon(":/res/images/network-excellent.svg").pixmap(QSize(16, 16))),
	  goodPixmap(QIcon(":/res/images/network-good.svg").pixmap(QSize(16, 16))),
	  mediocrePixmap(QIcon(":/res/images/network-mediocre.svg").pixmap(QSize(16, 16))),
	  badPixmap(QIcon(":/res/images/network-bad.svg").pixmap(QSize(16, 16))),
	  recordingActivePixmap(QIcon(":/res/images/recording-active.svg").pixmap(QSize(16, 16))),
	  recordingPausePixmap(QIcon(":/res/images/recording-pause.svg").pixmap(QSize(16, 16))),
	  streamingActivePixmap(QIcon(":/res/images/streaming-active.svg").pixmap(QSize(16, 16)))
{
	congestionArray.reserve(congestionUpdateSeconds);

	statusWidget = new StatusBarWidget(this);
	statusWidget->ui->delayInfo->setText("");
	statusWidget->ui->droppedFrames->setText(QTStr("DroppedFrames").arg("0", "0.0"));
	statusWidget->ui->statusIcon->setPixmap(inactivePixmap);
	statusWidget->ui->streamIcon->setPixmap(streamingInactivePixmap);
	statusWidget->ui->streamTime->setDisabled(true);
	statusWidget->ui->recordIcon->setPixmap(recordingInactivePixmap);
	statusWidget->ui->recordTime->setDisabled(true);
	statusWidget->ui->delayFrame->hide();
	statusWidget->ui->issuesFrame->hide();
	statusWidget->ui->kbps->hide();

	companionStatusFrame = new QFrame(statusWidget);
	companionStatusFrame->setObjectName(QStringLiteral("companionStatusFrame"));
	companionStatusFrame->setFrameShape(QFrame::NoFrame);
	companionStatusFrame->setFrameShadow(QFrame::Plain);
	companionStatusFrame->setLineWidth(0);
	auto *companionLayout = new QHBoxLayout(companionStatusFrame);
	companionLayout->setContentsMargins(6, 0, 0, 0);
	companionLayout->setSpacing(4);

	companionStatusLabel = new QLabel(QTStr("Basic.StatusBar.CompanionVertical"), companionStatusFrame);
	companionStatusLabel->setObjectName(QStringLiteral("companionStatusLabel"));
	companionLayout->addWidget(companionStatusLabel);

	companionStreamIcon = new QLabel(companionStatusFrame);
	companionStreamIcon->setPixmap(streamingInactivePixmap);
	companionLayout->addWidget(companionStreamIcon);

	companionStreamTime = new QLabel(QStringLiteral("00:00:00"), companionStatusFrame);
	companionStreamTime->setObjectName(QStringLiteral("companionStreamTime"));
	companionStreamTime->setDisabled(true);
	companionLayout->addWidget(companionStreamTime);

	companionRecordIcon = new QLabel(companionStatusFrame);
	companionRecordIcon->setPixmap(recordingInactivePixmap);
	companionLayout->addWidget(companionRecordIcon);

	companionRecordTime = new QLabel(QStringLiteral("00:00:00"), companionStatusFrame);
	companionRecordTime->setObjectName(QStringLiteral("companionRecordTime"));
	companionRecordTime->setDisabled(true);
	companionLayout->addWidget(companionRecordTime);
	companionStatusFrame->hide();

	if (auto *row = qobject_cast<QBoxLayout *>(statusWidget->layout())) {
		int recordIdx = row->indexOf(statusWidget->ui->recordFrame);
		if (recordIdx >= 0) {
			row->insertWidget(recordIdx + 1, companionStatusFrame);
		} else {
			row->addWidget(companionStatusFrame);
		}
	} else {
		addPermanentWidget(companionStatusFrame);
	}

	if (GpuStatus::Available()) {
		gpuStatusButton = new QPushButton(statusWidget);
		gpuStatusButton->setObjectName("gpuStatusButton");
		gpuStatusButton->setFlat(true);
		gpuStatusButton->setText(QTStr("Basic.StatusBar.Gpu.Unavailable"));
		gpuStatusButton->setAccessibleName(QTStr("Basic.StatusBar.Gpu.Unavailable"));
		connect(gpuStatusButton, &QPushButton::clicked, this, &OBSBasicStatusBar::ShowGpuStatusDialog);
		/* Next to the CPU usage, where people look for performance (#1003). */
		auto *row = qobject_cast<QBoxLayout *>(statusWidget->layout());
		if (row) {
			row->insertWidget(row->indexOf(statusWidget->ui->cpuFrame), gpuStatusButton);
		} else {
			addPermanentWidget(gpuStatusButton);
		}

		gpuStatusTimer = new QTimer(this);
		connect(gpuStatusTimer, &QTimer::timeout, this, &OBSBasicStatusBar::GpuStatusTick);
		/* Armed by showEvent: a hidden status bar keeps no 1 Hz wakeup (#6578). */
	}

	updateBadgeButton = new UpdateBadgeButton(statusWidget);
	updateBadgeButton->SetReducedMotion(PlatformPrefersReducedMotion());
	connect(updateBadgeButton, &QPushButton::clicked, this, &OBSBasicStatusBar::UpdateBadgeClicked);
	if (auto *row = qobject_cast<QBoxLayout *>(statusWidget->layout())) {
		int insertIndex = gpuStatusButton ? row->indexOf(gpuStatusButton)
						  : row->indexOf(statusWidget->ui->cpuFrame);
		if (insertIndex < 0) {
			insertIndex = 0;
		}
		row->insertWidget(insertIndex, updateBadgeButton);
	} else {
		addPermanentWidget(updateBadgeButton);
	}

	addPermanentWidget(statusWidget, 1);
	setMinimumHeight(statusWidget->height());

	UpdateIcons();
	connect(App(), &OBSApp::StyleChanged, this, &OBSBasicStatusBar::UpdateIcons);

	messageTimer = new QTimer(this);
	messageTimer->setSingleShot(true);
	connect(messageTimer, &QTimer::timeout, this, &OBSBasicStatusBar::clearMessage);

	clearMessage();
}

void OBSBasicStatusBar::Activate()
{
	if (!active) {
		refreshTimer = new QTimer(this);
		connect(refreshTimer, &QTimer::timeout, this, &OBSBasicStatusBar::UpdateStatusBar);

		uint32_t total, skipped;
		obs_get_video_frame_counts(&total, &skipped);

		totalStreamSeconds = 0;
		totalRecordSeconds = 0;
		totalCompanionRecordSeconds = 0;
		totalCompanionStreamSeconds = 0;
		lastSkippedFrameCount = 0;
		startSkippedFrameCount = skipped;
		startTotalFrameCount = total;

		refreshTimer->start(1000);
		active = true;

		if (streamOutput) {
			statusWidget->ui->statusIcon->setPixmap(inactivePixmap);
		}
	}

	if (streamOutput) {
		statusWidget->ui->streamIcon->setPixmap(streamingActivePixmap);
		statusWidget->ui->streamTime->setDisabled(false);
		statusWidget->ui->issuesFrame->show();
		statusWidget->ui->kbps->show();
		firstCongestionUpdate = true;
	}

	if (recordOutput) {
		statusWidget->ui->recordIcon->setPixmap(recordingActivePixmap);
		statusWidget->ui->recordTime->setDisabled(false);
	}

	if (companionRecordOutput && companionRecordIcon && companionRecordTime) {
		companionRecordIcon->setPixmap(companionRecordPaused ? recordingPausePixmap : recordingActivePixmap);
		companionRecordTime->setDisabled(false);
		UpdateCompanionRecordTimeLabel();
	}

	if (companionStreamOutput && companionStreamIcon && companionStreamTime) {
		companionStreamIcon->setPixmap(streamingActivePixmap);
		companionStreamTime->setDisabled(false);
		UpdateCompanionStreamTimeLabel();
	}
}

void OBSBasicStatusBar::Deactivate()
{
	OBSBasic *main = qobject_cast<OBSBasic *>(parent());
	if (!main) {
		return;
	}

	if (!streamOutput) {
		statusWidget->ui->streamTime->setText(QString("00:00:00"));
		statusWidget->ui->streamTime->setDisabled(true);
		statusWidget->ui->streamIcon->setPixmap(streamingInactivePixmap);
		statusWidget->ui->statusIcon->setPixmap(inactivePixmap);
		statusWidget->ui->delayFrame->hide();
		statusWidget->ui->issuesFrame->hide();
		statusWidget->ui->kbps->hide();
		totalStreamSeconds = 0;
		congestionArray.clear();
		disconnected = false;
		firstCongestionUpdate = false;
	}

	if (!recordOutput) {
		statusWidget->ui->recordTime->setText(QString("00:00:00"));
		statusWidget->ui->recordTime->setDisabled(true);
		statusWidget->ui->recordIcon->setPixmap(recordingInactivePixmap);
		totalRecordSeconds = 0;
	}

	if (!companionRecordOutput) {
		if (companionRecordTime) {
			companionRecordTime->setText(QStringLiteral("00:00:00"));
			companionRecordTime->setDisabled(true);
		}
		if (companionRecordIcon) {
			companionRecordIcon->setPixmap(recordingInactivePixmap);
		}
		totalCompanionRecordSeconds = 0;
		companionRecordPaused = false;
		companionRecordLinked = false;
		companionPauseIconToggle = false;
	}

	if (!companionStreamOutput) {
		if (companionStreamTime) {
			companionStreamTime->setText(QStringLiteral("00:00:00"));
			companionStreamTime->setDisabled(true);
		}
		if (companionStreamIcon) {
			companionStreamIcon->setPixmap(streamingInactivePixmap);
		}
		totalCompanionStreamSeconds = 0;
		companionStreamLinked = false;
	}

	if (main->outputHandler && !main->outputHandler->Active() && !streamOutput && !recordOutput &&
	    !companionRecordOutput && !companionStreamOutput) {
		delete refreshTimer;

		statusWidget->ui->delayInfo->setText("");
		statusWidget->ui->droppedFrames->setText(QTStr("DroppedFrames").arg("0", "0.0"));
		statusWidget->ui->kbps->setText("0 kbps");

		delaySecTotal = 0;
		delaySecStarting = 0;
		delaySecStopping = 0;
		reconnectTimeout = 0;
		active = false;
		overloadedNotify = true;

		statusWidget->ui->statusIcon->setPixmap(inactivePixmap);
	}
}

void OBSBasicStatusBar::UpdateDelayMsg()
{
	QString msg;

	if (delaySecTotal) {
		if (delaySecStarting && !delaySecStopping) {
			msg = QTStr("Basic.StatusBar.DelayStartingIn");
			msg = msg.arg(QString::number(delaySecStarting));

		} else if (!delaySecStarting && delaySecStopping) {
			msg = QTStr("Basic.StatusBar.DelayStoppingIn");
			msg = msg.arg(QString::number(delaySecStopping));

		} else if (delaySecStarting && delaySecStopping) {
			msg = QTStr("Basic.StatusBar.DelayStartingStoppingIn");
			msg = msg.arg(QString::number(delaySecStopping), QString::number(delaySecStarting));
		} else {
			msg = QTStr("Basic.StatusBar.Delay");
			msg = msg.arg(QString::number(delaySecTotal));
		}

		if (!statusWidget->ui->delayFrame->isVisible()) {
			statusWidget->ui->delayFrame->show();
		}

		statusWidget->ui->delayInfo->setText(msg);
	}
}

void OBSBasicStatusBar::UpdateBandwidth()
{
	if (!streamOutput) {
		return;
	}

	if (++seconds < bitrateUpdateSeconds) {
		return;
	}

	OBSOutput output = OBSGetStrongRef(streamOutput);
	if (!output) {
		return;
	}

	uint64_t bytesSent = obs_output_get_total_bytes(output);
	uint64_t bytesSentTime = os_gettime_ns();

	if (bytesSent < lastBytesSent) {
		bytesSent = 0;
	}
	if (bytesSent == 0) {
		lastBytesSent = 0;
	}

	uint64_t bitsBetween = (bytesSent - lastBytesSent) * 8;

	double timePassed = double(bytesSentTime - lastBytesSentTime) / 1000000000.0;

	double kbitsPerSec = double(bitsBetween) / timePassed / 1000.0;

	QString text;
	text += QString::number(kbitsPerSec, 'f', 0) + QString(" kbps");

	statusWidget->ui->kbps->setText(text);
	statusWidget->ui->kbps->setMinimumWidth(statusWidget->ui->kbps->width());

	if (!statusWidget->ui->kbps->isVisible()) {
		statusWidget->ui->kbps->show();
	}

	lastBytesSent = bytesSent;
	lastBytesSentTime = bytesSentTime;
	seconds = 0;
}

void OBSBasicStatusBar::UpdateCPUUsage()
{
	OBSBasic *main = qobject_cast<OBSBasic *>(parent());
	if (!main) {
		return;
	}

	QString text;
	text += QString("CPU: ") + QString::number(main->GetCPUUsage(), 'f', 1) + QString("%");

	statusWidget->ui->cpuUsage->setText(text);
	statusWidget->ui->cpuUsage->setMinimumWidth(statusWidget->ui->cpuUsage->width());

	UpdateCurrentFPS();
}

void OBSBasicStatusBar::UpdateCurrentFPS()
{
	struct obs_video_info ovi;
	obs_get_video_info(&ovi);
	float targetFPS = (float)ovi.fps_num / (float)ovi.fps_den;

	QString text = QString::asprintf("%.2f / %.2f FPS", obs_get_active_fps(), targetFPS);

	statusWidget->ui->fpsCurrent->setText(text);
	statusWidget->ui->fpsCurrent->setMinimumWidth(statusWidget->ui->fpsCurrent->width());
}

void OBSBasicStatusBar::UpdateStreamTime()
{
	totalStreamSeconds++;

	int secondsPart = totalStreamSeconds % 60;
	int totalMinutes = totalStreamSeconds / 60;
	int minutes = totalMinutes % 60;
	int hours = totalMinutes / 60;

	QString text = QString::asprintf("%02d:%02d:%02d", hours, minutes, secondsPart);
	statusWidget->ui->streamTime->setText(text);
	if (streamOutput && !statusWidget->ui->streamTime->isEnabled()) {
		statusWidget->ui->streamTime->setDisabled(false);
	}

	if (reconnectTimeout > 0) {
		QString msg = QTStr("Basic.StatusBar.Reconnecting")
				      .arg(QString::number(retries), QString::number(reconnectTimeout));
		showMessage(msg);
		disconnected = true;
		statusWidget->ui->statusIcon->setPixmap(disconnectedPixmap);
		congestionArray.clear();
		reconnectTimeout--;

	} else if (retries > 0) {
		QString msg = QTStr("Basic.StatusBar.AttemptingReconnect");
		showMessage(msg.arg(QString::number(retries)));
	}

	if (delaySecStopping > 0 || delaySecStarting > 0) {
		if (delaySecStopping > 0) {
			--delaySecStopping;
		}
		if (delaySecStarting > 0) {
			--delaySecStarting;
		}
		UpdateDelayMsg();
	}
}

extern volatile bool recording_paused;

void OBSBasicStatusBar::UpdateRecordTime()
{
	bool paused = os_atomic_load_bool(&recording_paused);

	if (!paused) {
		totalRecordSeconds++;

		if (recordOutput && !statusWidget->ui->recordTime->isEnabled()) {
			statusWidget->ui->recordTime->setDisabled(false);
		}
	} else {
		statusWidget->ui->recordIcon->setPixmap(streamPauseIconToggle ? recordingPauseInactivePixmap
									      : recordingPausePixmap);

		streamPauseIconToggle = !streamPauseIconToggle;
	}

	UpdateRecordTimeLabel();
}

void OBSBasicStatusBar::UpdateRecordTimeLabel()
{
	int secondsPart = totalRecordSeconds % 60;
	int totalMinutes = totalRecordSeconds / 60;
	int minutes = totalMinutes % 60;
	int hours = totalMinutes / 60;

	QString text = QString::asprintf("%02d:%02d:%02d", hours, minutes, secondsPart);
	if (os_atomic_load_bool(&recording_paused)) {
		text += QStringLiteral(" (PAUSED)");
	}

	statusWidget->ui->recordTime->setText(text);
}

void OBSBasicStatusBar::UpdateCompanionRecordTime()
{
	if (!companionRecordPaused) {
		totalCompanionRecordSeconds++;
		if (companionRecordOutput && companionRecordTime && !companionRecordTime->isEnabled()) {
			companionRecordTime->setDisabled(false);
		}
	} else if (companionRecordIcon) {
		companionRecordIcon->setPixmap(companionPauseIconToggle ? recordingPauseInactivePixmap
									: recordingPausePixmap);
		companionPauseIconToggle = !companionPauseIconToggle;
	}

	UpdateCompanionRecordTimeLabel();
}

void OBSBasicStatusBar::UpdateCompanionRecordTimeLabel()
{
	if (!companionRecordTime) {
		return;
	}
	const std::string formatted =
		FormatCompanionRecordTime(totalCompanionRecordSeconds, companionRecordPaused, companionRecordLinked);
	companionRecordTime->setText(QT_UTF8(formatted.c_str()));
}

void OBSBasicStatusBar::UpdateCompanionStreamTime()
{
	totalCompanionStreamSeconds++;
	if (companionStreamOutput && companionStreamTime && !companionStreamTime->isEnabled()) {
		companionStreamTime->setDisabled(false);
	}
	UpdateCompanionStreamTimeLabel();
}

void OBSBasicStatusBar::UpdateCompanionStreamTimeLabel()
{
	if (!companionStreamTime) {
		return;
	}
	const std::string formatted = FormatCompanionStreamTime(totalCompanionStreamSeconds, companionStreamLinked);
	companionStreamTime->setText(QT_UTF8(formatted.c_str()));
}

void OBSBasicStatusBar::UpdateDroppedFrames()
{
	if (!streamOutput) {
		return;
	}

	OBSOutput output = OBSGetStrongRef(streamOutput);
	if (!output) {
		return;
	}

	int totalDropped = obs_output_get_frames_dropped(output);
	int totalFrames = obs_output_get_total_frames(output);
	double percent = (double)totalDropped / (double)totalFrames * 100.0;

	if (!totalFrames) {
		return;
	}

	QString text = QTStr("DroppedFrames");
	text = text.arg(QString::number(totalDropped), QString::number(percent, 'f', 1));
	statusWidget->ui->droppedFrames->setText(text);

	if (!statusWidget->ui->issuesFrame->isVisible()) {
		statusWidget->ui->issuesFrame->show();
	}

	/* ----------------------------------- *
	 * calculate congestion color          */

	float congestion = obs_output_get_congestion(output);
	float avgCongestion = (congestion + lastCongestion) * 0.5f;
	if (avgCongestion < congestion) {
		avgCongestion = congestion;
	}
	if (avgCongestion > 1.0f) {
		avgCongestion = 1.0f;
	}

	lastCongestion = congestion;

	if (disconnected) {
		return;
	}

	bool update = firstCongestionUpdate;
	float congestionOverTime = avgCongestion;

	if (congestionArray.size() >= congestionUpdateSeconds) {
		congestionOverTime = accumulate(congestionArray.begin(), congestionArray.end(), 0.0f) /
				     (float)congestionArray.size();
		congestionArray.clear();
		update = true;
	} else {
		congestionArray.emplace_back(avgCongestion);
	}

	if (update) {
		if (congestionOverTime <= excellentThreshold + EPSILON) {
			statusWidget->ui->statusIcon->setPixmap(excellentPixmap);
		} else if (congestionOverTime <= goodThreshold) {
			statusWidget->ui->statusIcon->setPixmap(goodPixmap);
		} else if (congestionOverTime <= mediocreThreshold) {
			statusWidget->ui->statusIcon->setPixmap(mediocrePixmap);
		} else if (congestionOverTime <= badThreshold) {
			statusWidget->ui->statusIcon->setPixmap(badPixmap);
		}

		firstCongestionUpdate = false;
	}
}

void OBSBasicStatusBar::OBSOutputReconnect(void *data, calldata_t *params)
{
	OBSBasicStatusBar *statusBar = static_cast<OBSBasicStatusBar *>(data);

	int seconds = (int)calldata_int(params, "timeout_sec");
	QMetaObject::invokeMethod(statusBar, &OBSBasicStatusBar::Reconnect, seconds);
}

void OBSBasicStatusBar::OBSOutputReconnectSuccess(void *data, calldata_t *)
{
	OBSBasicStatusBar *statusBar = static_cast<OBSBasicStatusBar *>(data);

	QMetaObject::invokeMethod(statusBar, &OBSBasicStatusBar::ReconnectSuccess);
}

void OBSBasicStatusBar::Reconnect(int timeoutSeconds)
{
	OBSBasic *main = qobject_cast<OBSBasic *>(parent());

	if (!retries) {
		main->SysTrayNotify(QTStr("Basic.SystemTray.Message.Reconnecting"), QSystemTrayIcon::Warning);
	}

	reconnectTimeout = timeoutSeconds;

	if (streamOutput) {
		OBSOutput output = OBSGetStrongRef(streamOutput);
		if (!output) {
			return;
		}

		delaySecTotal = static_cast<int>(obs_output_get_active_delay(output));
		UpdateDelayMsg();

		retries++;
	}
}

void OBSBasicStatusBar::ReconnectClear()
{
	retries = 0;
	reconnectTimeout = 0;
	seconds = -1;
	lastBytesSent = 0;
	lastBytesSentTime = os_gettime_ns();
	delaySecTotal = 0;
	UpdateDelayMsg();
}

void OBSBasicStatusBar::ReconnectSuccess()
{
	OBSBasic *main = qobject_cast<OBSBasic *>(parent());

	QString msg = QTStr("Basic.StatusBar.ReconnectSuccessful");
	showMessage(msg, 4000);
	main->SysTrayNotify(msg, QSystemTrayIcon::Information);
	ReconnectClear();

	if (streamOutput) {
		OBSOutput output = OBSGetStrongRef(streamOutput);
		if (!output) {
			return;
		}

		delaySecTotal = static_cast<int>(obs_output_get_active_delay(output));
		UpdateDelayMsg();
		disconnected = false;
		firstCongestionUpdate = true;
	}
}

void OBSBasicStatusBar::UpdateStatusBar()
{
	OBSBasic *main = qobject_cast<OBSBasic *>(parent());

	UpdateBandwidth();

	if (streamOutput) {
		UpdateStreamTime();
	}

	if (recordOutput) {
		UpdateRecordTime();
	}

	if (companionRecordOutput) {
		UpdateCompanionRecordTime();
	}

	if (companionStreamOutput) {
		UpdateCompanionStreamTime();
	}

	UpdateDroppedFrames();

	/* Includes encoders that rescale the output on their own video mix.
	 * Such a mix and its counts go away when its encoder stops, so start
	 * counting again when the totals drop. */
	uint32_t total_frames, skipped_frames;
	obs_get_video_frame_counts(&total_frames, &skipped_frames);

	if (total_frames < startTotalFrameCount || skipped_frames < startSkippedFrameCount) {
		startTotalFrameCount = total_frames;
		startSkippedFrameCount = skipped_frames;
		lastSkippedFrameCount = 0;
	}

	int skipped = int(skipped_frames - startSkippedFrameCount);
	int total = int(total_frames - startTotalFrameCount);

	int diff = skipped - lastSkippedFrameCount;
	double percentage = double(skipped) / double(total) * 100.0;

	if (diff > 10 && percentage >= 0.1f) {
		showMessage(QTStr("HighResourceUsage"), 4000);
		if (!main->isVisible() && overloadedNotify) {
			main->SysTrayNotify(QTStr("HighResourceUsage"), QSystemTrayIcon::Warning);
			overloadedNotify = false;
		}
	}

	lastSkippedFrameCount = skipped;
}

void OBSBasicStatusBar::StreamDelayStarting(int sec)
{
	OBSBasic *main = qobject_cast<OBSBasic *>(parent());
	if (!main || !main->outputHandler) {
		return;
	}

	OBSOutputAutoRelease output = obs_frontend_get_streaming_output();
	streamOutput = OBSGetWeakRef(output);

	delaySecTotal = delaySecStarting = sec;
	UpdateDelayMsg();
	Activate();
}

void OBSBasicStatusBar::StreamDelayStopping(int sec)
{
	delaySecTotal = delaySecStopping = sec;
	UpdateDelayMsg();
}

void OBSBasicStatusBar::StreamStarted(obs_output_t *output)
{
	streamOutput = OBSGetWeakRef(output);

	streamSigs.emplace_back(obs_output_get_signal_handler(output), "reconnect", OBSOutputReconnect, this);
	streamSigs.emplace_back(obs_output_get_signal_handler(output), "reconnect_success", OBSOutputReconnectSuccess,
				this);

	retries = 0;
	lastBytesSent = 0;
	lastBytesSentTime = os_gettime_ns();
	Activate();
}

void OBSBasicStatusBar::StreamStopped()
{
	if (streamOutput) {
		streamSigs.clear();

		ReconnectClear();
		streamOutput = nullptr;
		clearMessage();
		Deactivate();
	}
}

void OBSBasicStatusBar::RecordingStarted(obs_output_t *output)
{
	recordOutput = OBSGetWeakRef(output);
	Activate();
}

void OBSBasicStatusBar::RecordingStopped()
{
	recordOutput = nullptr;
	Deactivate();
}

void OBSBasicStatusBar::RecordingPaused()
{
	if (recordOutput) {
		statusWidget->ui->recordIcon->setPixmap(recordingPausePixmap);
		streamPauseIconToggle = true;
	}

	UpdateRecordTimeLabel();
}

void OBSBasicStatusBar::RecordingUnpaused()
{
	if (recordOutput) {
		statusWidget->ui->recordIcon->setPixmap(recordingActivePixmap);
	}

	UpdateRecordTimeLabel();
}

void OBSBasicStatusBar::SetCompanionCanvasVisible(bool visible, const QString &label)
{
	if (companionStatusLabel && !label.isEmpty()) {
		companionStatusLabel->setText(label);
	}
	if (companionStatusFrame) {
		companionStatusFrame->setVisible(visible || static_cast<bool>(companionRecordOutput) ||
						 static_cast<bool>(companionStreamOutput));
	}
}

void OBSBasicStatusBar::CompanionRecordingStarted(obs_output_t *output, bool linked)
{
	companionRecordOutput = OBSGetWeakRef(output);
	companionRecordLinked = linked;
	companionRecordPaused = false;
	companionPauseIconToggle = false;
	totalCompanionRecordSeconds = 0;
	if (companionStatusFrame) {
		companionStatusFrame->show();
	}
	Activate();
}

void OBSBasicStatusBar::CompanionRecordingStopped()
{
	companionRecordOutput = nullptr;
	companionRecordLinked = false;
	companionRecordPaused = false;
	companionPauseIconToggle = false;
	Deactivate();
}

void OBSBasicStatusBar::CompanionRecordingPaused()
{
	companionRecordPaused = true;
	companionPauseIconToggle = true;
	if (companionRecordOutput && companionRecordIcon) {
		companionRecordIcon->setPixmap(recordingPausePixmap);
	}
	UpdateCompanionRecordTimeLabel();
}

void OBSBasicStatusBar::CompanionRecordingUnpaused()
{
	companionRecordPaused = false;
	companionPauseIconToggle = false;
	if (companionRecordOutput && companionRecordIcon) {
		companionRecordIcon->setPixmap(recordingActivePixmap);
	}
	UpdateCompanionRecordTimeLabel();
}

void OBSBasicStatusBar::CompanionStreamingStarted(obs_output_t *output, bool linked)
{
	companionStreamOutput = OBSGetWeakRef(output);
	companionStreamLinked = linked;
	totalCompanionStreamSeconds = 0;
	if (companionStatusFrame) {
		companionStatusFrame->show();
	}
	Activate();
}

void OBSBasicStatusBar::CompanionStreamingStopped()
{
	companionStreamOutput = nullptr;
	companionStreamLinked = false;
	Deactivate();
}

static QPixmap GetPixmap(const QString &filename)
{
	QString path = obs_frontend_is_theme_dark() ? "theme:Dark/" : ":/res/images/";
	return QIcon(path + filename).pixmap(QSize(16, 16));
}

void OBSBasicStatusBar::UpdateIcons()
{
	disconnectedPixmap = GetPixmap("network-disconnected.svg");
	inactivePixmap = GetPixmap("network-inactive.svg");

	streamingInactivePixmap = GetPixmap("streaming-inactive.svg");

	recordingInactivePixmap = GetPixmap("recording-inactive.svg");
	recordingPauseInactivePixmap = GetPixmap("recording-pause-inactive.svg");

	/* Reset monotonic width lock when theme/font changes (#6901). */
	if (gpuStatusButton) {
		gpuStatusButton->setMinimumWidth(0);
	}

	bool streaming = obs_frontend_streaming_active();

	if (!streaming) {
		statusWidget->ui->streamIcon->setPixmap(streamingInactivePixmap);
		statusWidget->ui->statusIcon->setPixmap(inactivePixmap);
	} else {
		if (disconnected) {
			statusWidget->ui->statusIcon->setPixmap(disconnectedPixmap);
		}
	}

	bool recording = obs_frontend_recording_active();

	if (!recording) {
		statusWidget->ui->recordIcon->setPixmap(recordingInactivePixmap);
	}

	if (!companionRecordOutput && companionRecordIcon) {
		companionRecordIcon->setPixmap(recordingInactivePixmap);
	}

	if (!companionStreamOutput && companionStreamIcon) {
		companionStreamIcon->setPixmap(streamingInactivePixmap);
	}
}

void OBSBasicStatusBar::showMessage(const QString &message, int timeout)
{
	messageTimer->stop();

	statusWidget->ui->message->setText(message);

	if (timeout) {
		messageTimer->start(timeout);
	}
}

void OBSBasicStatusBar::clearMessage()
{
	statusWidget->ui->message->setText("");
}

void OBSBasicStatusBar::ShowUpdateBadge(const QString &version, const QString &currentVersion, const QString &channel)
{
	if (!updateBadgeButton) {
		return;
	}
	const char *channelKey = channel == QStringLiteral("nightly") ? "Basic.Settings.General.ChannelName.nightly"
								      : "Basic.Settings.General.ChannelName.stable";
	QString channelLabel = QTStr(channelKey);
	if (channelLabel.startsWith("Basic.Settings.")) {
		channelLabel = channel == QStringLiteral("nightly") ? QStringLiteral("Nightly")
								    : QStringLiteral("Stable");
	}
	const QString label = QTStr("Basic.StatusBar.UpdateAvailable").arg(version);
	const QString tooltip =
		QTStr("Basic.StatusBar.UpdateAvailable.Tooltip").arg(currentVersion, version, channelLabel);
	updateBadgeButton->SetReducedMotion(PlatformPrefersReducedMotion());
	updateBadgeButton->SetUpdateAvailable(label, tooltip, label);
}

void OBSBasicStatusBar::HideUpdateBadge()
{
	if (!updateBadgeButton) {
		return;
	}
	updateBadgeButton->ClearUpdateAvailable();
}

static QColor GpuStatusColor(GpuStatus::State state)
{
	switch (state) {
	case GpuStatus::State::Green:
		return QColor(0x2e, 0xb8, 0x4b);
	case GpuStatus::State::Yellow:
		return QColor(0xe8, 0xb0, 0x0c);
	case GpuStatus::State::Red:
		break;
	}
	return QColor(0xd9, 0x30, 0x25);
}

void OBSBasicStatusBar::GpuStatusTick()
{
	if (!obs_get_video()) {
		return;
	}
	GpuStatus::Sample();
	/* Every second, like the CPU label: the report only reads the last
	 * utilization sample (#1025). */
	UpdateGpuStatus();
}

void OBSBasicStatusBar::UpdateGpuStatus()
{
	if (!gpuStatusButton || !obs_get_video()) {
		return;
	}

	GpuStatus::Info info = GpuStatus::Query();

	QPixmap dot(12, 12);
	dot.fill(Qt::transparent);
	QPainter painter(&dot);
	painter.setRenderHint(QPainter::Antialiasing);
	painter.setPen(Qt::NoPen);
	painter.setBrush(GpuStatusColor(info.state));
	painter.drawEllipse(0, 0, 12, 12);
	painter.end();

	const char *key = info.state == GpuStatus::State::Green    ? "Basic.StatusBar.GpuStatus.Green"
			  : info.state == GpuStatus::State::Yellow ? "Basic.StatusBar.GpuStatus.Yellow"
								   : "Basic.StatusBar.GpuStatus.Red";
	QStringList tooltip;
	if (!info.model.gpus.empty()) {
		const auto lines = GpuStatusViewModel::BuildTooltipLines(info.model, GpuStatus::LocalizedStrings());
		for (const auto &line : lines) {
			tooltip << QString::fromStdString(line);
		}
	} else {
		tooltip << QTStr(key) << info.summary << info.details
			<< QString::fromStdString(GpuStatus::LocalizedStrings().tooltipFooter);
	}
	gpuStatusButton->setIcon(QIcon(dot));
	gpuStatusButton->setText(info.label);
	/* Grow only, so "GPU: 9%" -> "GPU: 10%" does not shift the bar. */
	gpuStatusButton->setMinimumWidth(
		std::max(gpuStatusButton->minimumWidth(), gpuStatusButton->sizeHint().width()));
	gpuStatusButton->setToolTip(tooltip.join("\n"));
	gpuStatusButton->setAccessibleName(info.label);
	gpuStatusButton->setAccessibleDescription(QTStr(key));
}

void OBSBasicStatusBar::ShowGpuStatusDialog()
{
	UpdateGpuStatus();
	if (!gpuStatusDialog) {
		gpuStatusDialog = new OBSGpuStatusDialog(window());
	}
	gpuStatusDialog->RefreshNow();
	gpuStatusDialog->show();
	gpuStatusDialog->raise();
	gpuStatusDialog->activateWindow();
}

void OBSBasicStatusBar::ApplyGpuStatusTimer(bool shown)
{
	if (!gpuStatusTimer) {
		return;
	}
	const int interval = GpuStatusTimerPolicy::IntervalMs(GpuStatus::Available(), shown);
	if (interval == 0) {
		gpuStatusTimer->stop();
	} else if (!gpuStatusTimer->isActive()) {
		gpuStatusTimer->start(interval);
	}
}

void OBSBasicStatusBar::showEvent(QShowEvent *event)
{
	QStatusBar::showEvent(event);
	ApplyGpuStatusTimer(true);
}

/* Also sent, spontaneously, when the main window is minimized, while
 * isVisible() stays true; hence the explicit flag. */
void OBSBasicStatusBar::hideEvent(QHideEvent *event)
{
	QStatusBar::hideEvent(event);
	ApplyGpuStatusTimer(false);
}
