/******************************************************************************
    Copyright (C) 2026 obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <QEvent>
#include <QScrollArea>
#include <QScrollBar>

/* Holds the controls of a dock and scrolls them when the dock is too low for
 * all of them. Without it the controls set the least height of the dock, and
 * with that of the whole window: the main preview is squeezed, and a window
 * that cannot grow is laid out larger than it is (#7665).
 *
 * With enough room it is exactly as high as its controls, so there is no
 * scroll bar and no empty space. */
class ShrinkableControls : public QScrollArea {
public:
	explicit ShrinkableControls(QWidget *controls, QWidget *parent = nullptr) : QScrollArea(parent)
	{
		setFrameShape(QFrame::NoFrame);
		setHorizontalScrollBarPolicy(Qt::ScrollBarAlwaysOff);
		setSizePolicy(QSizePolicy::Preferred, QSizePolicy::Maximum);
		setWidgetResizable(true);
		setWidget(controls);
		/* The dock's own background, not the darker one of a list. */
		controls->setAutoFillBackground(false);
		viewport()->setAutoFillBackground(false);
	}

	QSize sizeHint() const override { return widget() ? widget()->sizeHint() : QScrollArea::sizeHint(); }

	QSize minimumSizeHint() const override
	{
		const int controls = widget() ? widget()->minimumSizeHint().width() : 0;
		return QSize(controls + verticalScrollBar()->sizeHint().width(),
			     QScrollArea::minimumSizeHint().height());
	}

protected:
	bool eventFilter(QObject *object, QEvent *event) override
	{
		const bool result = QScrollArea::eventFilter(object, event);
		/* A control was shown or hidden: the height to ask for changed. */
		if (object == widget() && event->type() == QEvent::LayoutRequest) {
			updateGeometry();
		}
		return result;
	}
};
