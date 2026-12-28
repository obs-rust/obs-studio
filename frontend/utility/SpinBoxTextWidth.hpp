#pragma once

#include <QAbstractSpinBox>
#include <QEvent>
#include <QMetaObject>
#include <QObject>

/* An application event filter that keeps a spin box wide enough for its own
 * text (obs-rust/obs-studio#7798).
 *
 * A theme's `min-width` on QSpinBox makes the style sheet call
 * setMinimumWidth() with that width plus padding and border. A layout then
 * uses this explicit minimum instead of the spin box's minimumSizeHint(),
 * which fits its longest number, its prefix and the buttons. Squeezed to that
 * minimum, the transition Duration showed "300 r" for "300 ms". After the
 * style sheet has set it, this filter raises such a minimum to the size hint.
 *
 * The fit is queued: the filter sees Polish before QWidget::event() polishes
 * the widget with the style, and StyleChange or FontChange before the spin
 * box drops its cached size hints. */
class SpinBoxTextWidth : public QObject {
public:
	using QObject::QObject;

	static void Fit(QAbstractSpinBox *box)
	{
		const int minimum = box->minimumWidth();
		const int hint = box->minimumSizeHint().width();
		/* No explicit minimum: the layout already uses the hint. */
		if (minimum > 0 && minimum < hint) {
			box->setMinimumWidth(hint);
		}
	}

protected:
	bool eventFilter(QObject *watched, QEvent *event) override
	{
		switch (event->type()) {
		case QEvent::Polish:
		case QEvent::StyleChange:
		case QEvent::FontChange:
			if (QAbstractSpinBox *box = qobject_cast<QAbstractSpinBox *>(watched)) {
				QMetaObject::invokeMethod(box, [box]() { Fit(box); }, Qt::QueuedConnection);
			}
			break;
		default:
			break;
		}
		return QObject::eventFilter(watched, event);
	}
};
