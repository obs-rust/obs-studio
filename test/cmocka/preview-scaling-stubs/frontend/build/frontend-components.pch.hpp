#pragma once

/* Stands in for frontend-components.pch.hpp in test_preview_scaling_label:
 * the two preview scaling widgets need only their headers, <cmath> and
 * QTStr(), which the test defines from the real en-US.ini. */

#include "frontend/components/OBSPreviewScalingComboBox.hpp"
#include "frontend/components/OBSPreviewScalingLabel.hpp"

#include <QString>

#include <cmath>

QString QTStr(const char *lookupVal);
