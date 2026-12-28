/* Stands in for the frontend-gpu-status PCH, so test_gpu_status_dialog_refresh
 * builds the real OBSGpuStatusDialog without the rest of the frontend. */

#pragma once

#include "frontend/components/gpu-status-dialog-parts.hpp"
#include "frontend/dialogs/OBSGpuStatusDialog.hpp"
#include "frontend/utility/GpuStatus.hpp"

#include <QAbstractItemView>
#include <QApplication>
#include <QCheckBox>
#include <QClipboard>
#include <QComboBox>
#include <QFrame>
#include <QHBoxLayout>
#include <QLabel>
#include <QPainter>
#include <QPixmap>
#include <QPlainTextEdit>
#include <QProgressBar>
#include <QPushButton>
#include <QScrollArea>
#include <QTimer>
#include <QToolButton>
#include <QVBoxLayout>

#include <algorithm>
#include <vector>

/* Without an app the dialog uses its built-in English text. */
struct GpuStatusDialogTestApp {
	bool TranslateString(const char *, const char **) const { return false; }
};

inline GpuStatusDialogTestApp *App()
{
	return nullptr;
}
