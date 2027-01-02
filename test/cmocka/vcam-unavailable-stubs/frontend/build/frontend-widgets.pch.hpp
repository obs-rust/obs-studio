#pragma once

/* Stand-in for the frontend's header: just what OBSBasicControls.cpp.hpp uses,
 * with an OBSBasic that only has the signals. For
 * frontend/tests/test_vcam_unavailable.cpp. */
#include "frontend/utility/VCamUnavailable.hpp"
#include "frontend/widgets/OBSBasicControls.hpp"

#include <QCoreApplication>
#include <QMenu>
#include <QMessageBox>
#include <QStyle>
#include <QWidget>

inline QString QTStr(const char *name)
{
	return QCoreApplication::translate("", name);
}

inline void setClasses(QWidget *widget, const QString &classes)
{
	widget->setProperty("class", classes);
}

class OBSBasic : public QWidget {
	Q_OBJECT

signals:
	void StreamingPreparing();
	void StreamingStarting(bool broadcastAutoStart);
	void StreamingStarted(bool withDelay);
	void StreamingStopping();
	void StreamingStopped(bool withDelay);
	void BroadcastStreamReady(bool ready);
	void BroadcastStreamActive();
	void BroadcastStreamStarted(bool autoStop);
	void RecordingStarted(bool pausable);
	void RecordingPaused();
	void RecordingUnpaused();
	void RecordingStopping();
	void RecordingStopped();
	void ReplayBufStarted();
	void ReplayBufStopping();
	void ReplayBufStopped();
	void VirtualCamStarted();
	void VirtualCamStopped();
	void PreviewProgramModeChanged(bool enabled);
	void BroadcastFlowEnabled(bool enabled);
	void ReplayBufEnabled(bool enabled);
	void VirtualCamEnabled();
	void VirtualCamUnavailable(const VCamUnavailableHint &hint);
};
