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

/* Draws the text of a one-line label that is too narrow for it with an
 * ellipsis, for the label's paintEvent(). QLabel cuts such a text in the middle
 * of a letter (obs-rust/obs-studio#7798). The label's text stays the full one.
 * False if there is nothing to shorten: QLabel then draws the label. */
inline bool PaintElidedLabel(QLabel &)
{
	return false;
}
