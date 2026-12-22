#pragma once

#include "StatusBarWidget.hpp"

#include <obs.hpp>

#include <QPointer>
#include <QStatusBar>

class OBSGpuStatusDialog;
class QFrame;
class QLabel;
class QPushButton;
class QTimer;
class UpdateBadgeButton;

class OBSBasicStatusBar : public QStatusBar {
	Q_OBJECT

private:
	StatusBarWidget *statusWidget = nullptr;

	OBSWeakOutputAutoRelease streamOutput;
	std::vector<OBSSignal> streamSigs;
	OBSWeakOutputAutoRelease recordOutput;
	OBSWeakOutputAutoRelease companionRecordOutput;
	OBSWeakOutputAutoRelease companionStreamOutput;
	bool active = false;
	bool overloadedNotify = true;
	bool streamPauseIconToggle = false;
	bool companionPauseIconToggle = false;
	bool companionRecordPaused = false;
	bool companionRecordLinked = false;
	bool companionStreamLinked = false;
	bool disconnected = false;
	bool firstCongestionUpdate = false;

	std::vector<float> congestionArray;

	int retries = 0;
	int totalStreamSeconds = 0;
	int totalRecordSeconds = 0;
	int totalCompanionRecordSeconds = 0;
	int totalCompanionStreamSeconds = 0;

	int reconnectTimeout = 0;

	int delaySecTotal = 0;
	int delaySecStarting = 0;
	int delaySecStopping = 0;

	uint32_t startSkippedFrameCount = 0;
	uint32_t startTotalFrameCount = 0;
	int lastSkippedFrameCount = 0;

	int seconds = 0;
	uint64_t lastBytesSent = 0;
	uint64_t lastBytesSentTime = 0;

	QPixmap excellentPixmap;
	QPixmap goodPixmap;
	QPixmap mediocrePixmap;
	QPixmap badPixmap;
	QPixmap disconnectedPixmap;
	QPixmap inactivePixmap;

	QPixmap recordingActivePixmap;
	QPixmap recordingPausePixmap;
	QPixmap recordingPauseInactivePixmap;
	QPixmap recordingInactivePixmap;
	QPixmap streamingActivePixmap;
	QPixmap streamingInactivePixmap;

	float lastCongestion = 0.0f;

	QPointer<QPushButton> gpuStatusButton;
	QPointer<QTimer> gpuStatusTimer;
	QPointer<OBSGpuStatusDialog> gpuStatusDialog;
	QPointer<UpdateBadgeButton> updateBadgeButton;
	QPointer<QFrame> companionStatusFrame;
	QPointer<QLabel> companionStatusLabel;
	QPointer<QLabel> companionStreamIcon;
	QPointer<QLabel> companionStreamTime;
	QPointer<QLabel> companionRecordIcon;
	QPointer<QLabel> companionRecordTime;

	QPointer<QTimer> refreshTimer;
	QPointer<QTimer> messageTimer;

	obs_output_t *GetOutput();

	void Activate();
	void Deactivate();

	void UpdateDelayMsg();
	void UpdateBandwidth();
	void UpdateStreamTime();
	void UpdateRecordTime();
	void UpdateRecordTimeLabel();
	void UpdateCompanionRecordTime();
	void UpdateCompanionRecordTimeLabel();
	void UpdateCompanionStreamTime();
	void UpdateCompanionStreamTimeLabel();
	void UpdateDroppedFrames();

	static void OBSOutputReconnect(void *data, calldata_t *params);
	static void OBSOutputReconnectSuccess(void *data, calldata_t *params);

signals:
	void UpdateBadgeClicked();

public slots:
	void UpdateCPUUsage();

	void clearMessage();
	void showMessage(const QString &message, int timeout = 0);
	void ShowUpdateBadge(const QString &version, const QString &currentVersion, const QString &channel);
	void HideUpdateBadge();

private slots:
	void Reconnect(int timeoutSeconds);
	void ReconnectSuccess();
	void UpdateStatusBar();
	void UpdateCurrentFPS();
	void UpdateIcons();
	void GpuStatusTick();
	void UpdateGpuStatus();
	void ShowGpuStatusDialog();
	void ApplyGpuStatusTimer(bool shown);

protected:
	void showEvent(QShowEvent *event) override;
	void hideEvent(QHideEvent *event) override;

public:
	OBSBasicStatusBar(QWidget *parent);

	void StreamDelayStarting(int sec);
	void StreamDelayStopping(int sec);
	void StreamStarted(obs_output_t *output);
	void StreamStopped();
	void RecordingStarted(obs_output_t *output);
	void RecordingStopped();
	void RecordingPaused();
	void RecordingUnpaused();
	void SetCompanionCanvasVisible(bool visible, const QString &label);
	void CompanionRecordingStarted(obs_output_t *output, bool linked);
	void CompanionRecordingStopped();
	void CompanionRecordingPaused();
	void CompanionRecordingUnpaused();
	void CompanionStreamingStarted(obs_output_t *output, bool linked);
	void CompanionStreamingStopped();

	void ReconnectClear();
};
