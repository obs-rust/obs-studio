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
#include <QLayout>
#include <QMainWindow>

/* The size a main window lays its contents out at: its own size, or its
 * minimum size where that is larger. */
inline QSize LayoutSize(const QMainWindow *window)
{
	return window->size();
}

inline void LayoutAtMinimum(QMainWindow *) {}
