/* Precompiled header (BUILD.md) for the frontend unity groups
 * frontend.gpu-status. C++. Every implementation file in them includes this header and
 * nothing else: the includes and macro setup below are theirs, in group and
 * file order. */

#pragma once

/* utility/GpuStatus.cpp */
#include "frontend/components/GpuFlameGraphWidget.hpp"
#include "frontend/dialogs/OBSGpuStatusDialog.hpp"
#include "frontend/utility/GpuStatus.hpp"
#include "frontend/utility/platform.hpp"

#ifdef OBS_GPU_STATUS
#include "frontend/utility/obs-gpu-status.h"
#endif

#include <Idian/CollapsibleGroup.hpp>
#include <Idian/Row.hpp>
#include <Idian/RowInfo.hpp>
#include <Idian/RowList.hpp>

#include <OBSApp.hpp>
#include <obs.h>

#include <QAbstractItemView>
#include <QApplication>
#include <QCheckBox>
#include <QClipboard>
#include <QComboBox>
#include <QFrame>
#include <QHBoxLayout>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QMouseEvent>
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
#include <cstring>
#include <mutex>
#include <vector>
