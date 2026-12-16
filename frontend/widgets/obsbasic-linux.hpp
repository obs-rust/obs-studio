/******************************************************************************
    Copyright (C) 2023 by Lain Bailey <lain@obsproject.com>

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

/* Main window features on Linux (#871, #6911): Ctrl+Q quits and the built-in
 * update checker is enabled. No include guard: this file defines nothing elsewhere. */
#ifdef __linux__
#define OBS_BASIC_QUIT_SHORTCUT 1
#define OBS_BASIC_UPDATER 1
#endif
