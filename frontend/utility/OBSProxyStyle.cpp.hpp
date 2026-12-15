#include "frontend/build/frontend-utility.pch.hpp"

void OBSProxyStyle::setHoistedBaseFont(const std::optional<QFont> &font)
{
	hoistedBaseFont = font;
}

void OBSProxyStyle::polish(QApplication *app)
{
	QProxyStyle::polish(app);
	if (hoistedBaseFont.has_value()) {
		/* QApplication::setStyle() unconditionally repopulates per-class
		 * platform fonts via initializeWidgetFontHash() right before
		 * calling app_style->polish(qApp). Re-applying the hoisted base
		 * font here clears those overrides in ~1 us (with zero
		 * FontChange events because app_font already matches) before
		 * setStyle() polishes any widgets (#6891). */
		QApplication::setFont(*hoistedBaseFont);
	}
}

int OBSProxyStyle::styleHint(StyleHint hint, const QStyleOption *option, const QWidget *widget,
			     QStyleHintReturn *returnData) const
{
	if (hint == SH_ComboBox_AllowWheelScrolling) {
		return 0;
	}
	if (hint == SH_ComboBox_UseNativePopup && UseNativeComboBoxPopup()) {
		return 1;
	}

	return QProxyStyle::styleHint(hint, option, widget, returnData);
}

int OBSInvisibleCursorProxyStyle::pixelMetric(PixelMetric metric, const QStyleOption *option,
					      const QWidget *widget) const
{

	if (metric == PM_TextCursorWidth) {
		return 0;
	}

	return QProxyStyle::pixelMetric(metric, option, widget);
}
