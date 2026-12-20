#pragma once

/* Narrow stand-in for the frontend components PCH
 * (test_volume_meter_early_audio): what VolumeMeter.cpp.hpp needs, with
 * OBSApp replaced. */

#include "frontend/components/VolumeMeter.hpp"
#include "frontend/components/VolumeMeterSnapshot.hpp"
#include "frontend/components/VolumeMeterTicker.hpp"

#include "volume-meter-main.hpp"

#include <util/platform.h>

#include <QApplication>
#include <QMouseEvent>
#include <QMutexLocker>
#include <QPainter>
#include <QStyle>
#include <QWheelEvent>
