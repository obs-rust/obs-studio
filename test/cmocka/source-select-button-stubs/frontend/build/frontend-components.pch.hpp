/* Stands in for the frontend-components PCH, so test_source_select_button
 * builds the real SourceSelectButton without the rest of the frontend. */

#pragma once

#include "source-select-thumbnails.hpp"
#include "frontend/components/SourceSelectButton.hpp"

#include <QApplication>
#include <QCursor>
#include <QDrag>
#include <QMimeData>
#include <QMouseEvent>
#include <QPainter>
#include <QStyle>
#include <QStyleOptionButton>

#include <algorithm>
