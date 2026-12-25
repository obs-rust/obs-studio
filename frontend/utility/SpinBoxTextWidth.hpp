#pragma once

#include <QAbstractSpinBox>
#include <QEvent>
#include <QObject>

/* An application event filter that keeps a spin box wide enough for its own
 * text (obs-rust/obs-studio#7798). RED stub: it does nothing yet. */
class SpinBoxTextWidth : public QObject {
public:
	using QObject::QObject;

	static void Fit(QAbstractSpinBox *) {}

protected:
	bool eventFilter(QObject *watched, QEvent *event) override { return QObject::eventFilter(watched, event); }
};
