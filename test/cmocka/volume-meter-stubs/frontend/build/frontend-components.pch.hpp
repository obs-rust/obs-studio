/* Stands in for the frontend-components PCH, so test_volume_meter_resize
 * builds the real VolumeMeter without the rest of the frontend. */

#pragma once

#include "frontend/components/VolumeMeter.hpp"
#include "frontend/components/VolumeMeterSnapshot.hpp"
#include "frontend/components/VolumeMeterTicker.hpp"
#include "frontend/components/volume-meter-app.hpp"

#include <util/platform.h>

#include <QApplication>
#include <QEvent>
#include <QMouseEvent>
#include <QPainter>
#include <QStyle>
#include <QStyleOption>
#include <QTimer>
