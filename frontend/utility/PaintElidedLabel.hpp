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

#include <QLabel>
#include <QPainter>
#include <QStyle>
#include <QStyleOption>

/* Where QLabel draws a text: inside the margin, and with its indent. A label
 * with a frame, which a padding in the theme gives it too, has one of half an
 * "x" by default. */
inline QRect LabelTextRect(const QLabel &label)
{
	const int margin = label.margin();
	QRect rect = label.contentsRect().marginsRemoved(QMargins(margin, margin, margin, margin));
	int indent = label.indent();
	if (indent < 0 && label.frameWidth() > 0) {
		indent = label.fontMetrics().horizontalAdvance(QLatin1Char('x')) / 2 - margin;
	}
	if (indent > 0) {
		const Qt::Alignment align = label.alignment();
		rect.adjust(align & Qt::AlignLeft ? indent : 0, align & Qt::AlignTop ? indent : 0,
			    align & Qt::AlignRight ? -indent : 0, align & Qt::AlignBottom ? -indent : 0);
	}
	return rect;
}

/* Draws the text of a one-line label that is too narrow for it with an
 * ellipsis, for the label's paintEvent(). QLabel cuts such a text in the middle
 * of a letter (obs-rust/obs-studio#7798). The label's text stays the full one.
 * False if there is nothing to shorten: QLabel then draws the label. */
inline bool PaintElidedLabel(QLabel &label)
{
	const QString text = label.text();
	const QRect room = LabelTextRect(label);
	if (room.width() <= 0 || label.wordWrap() || text.contains(QLatin1Char('\n')) || Qt::mightBeRichText(text) ||
	    label.fontMetrics().horizontalAdvance(text) <= room.width()) {
		return false;
	}

	QPainter painter(&label);
	QStyleOption option;
	option.initFrom(&label);
	label.style()->drawItemText(&painter, room, static_cast<int>(label.alignment()), option.palette,
				    label.isEnabled(),
				    label.fontMetrics().elidedText(text, Qt::ElideRight, room.width()),
				    label.foregroundRole());
	return true;
}
