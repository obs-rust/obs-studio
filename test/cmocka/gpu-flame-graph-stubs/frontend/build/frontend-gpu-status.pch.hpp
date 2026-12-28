/* Stands in for the frontend-gpu-status PCH, so test_gpu_flame_graph_rebuilds
 * builds the real GpuFlameGraphWidget without the rest of the frontend. */

#pragma once

#include "frontend/components/GpuFlameGraphWidget.hpp"

#include <obs.h>

#include <QCheckBox>
#include <QHBoxLayout>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QLabel>
#include <QMouseEvent>
#include <QPainter>
#include <QPushButton>
#include <QTimer>
#include <QVBoxLayout>

#include <algorithm>
#include <cmath>

/* Without an app the widget uses its built-in English text. */
struct FlameGraphTestApp {
	bool TranslateString(const char *, const char **) const { return false; }
};

inline FlameGraphTestApp *App()
{
	return nullptr;
}
