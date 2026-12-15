#pragma once

#include <QFont>
#include <QProxyStyle>

#include <optional>

class OBSProxyStyle : public QProxyStyle {
	Q_OBJECT

public:
	OBSProxyStyle() : QProxyStyle() {}

	OBSProxyStyle(const QString &key) : QProxyStyle(key) {}

	void setHoistedBaseFont(const std::optional<QFont> &font);
	using QProxyStyle::polish;
	void polish(QApplication *app) override;

	int styleHint(StyleHint hint, const QStyleOption *option, const QWidget *widget,
		      QStyleHintReturn *returnData) const override;

private:
	std::optional<QFont> hoistedBaseFont;
};

class OBSInvisibleCursorProxyStyle : public OBSProxyStyle {
	Q_OBJECT

public:
	OBSInvisibleCursorProxyStyle() : OBSProxyStyle() {}

	int pixelMetric(PixelMetric pm, const QStyleOption *option, const QWidget *widget) const override;
};
