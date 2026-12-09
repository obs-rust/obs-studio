/******************************************************************************
    Copyright (C) 2022-2026 pkv <pkv@obsproject.com>
    Copyright (C) 2026 by the obs-rust contributors

    This file is part of win-asio.
    It delegates sample-format validation and conversion to the Rust SIMD
    kernels in rust/obs-asio.

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 3 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "plugins/win-asio/build/win-asio-windows.pch.h"

bool asio_format_init(asio_sample_format *fmt, long type)
{
	int32_t bit_depth = 0;
	int32_t byte_stride = 0;
	bool is_float = false;

	if (!fmt || !obs_asio_format_init((int32_t)type, &bit_depth, &byte_stride, &is_float)) {
		if (fmt) {
			*fmt = (asio_sample_format){0};
		}
		return false;
	}

	fmt->asio_type = type;
	fmt->bit_depth = (int)bit_depth;
	fmt->byte_stride = (int)byte_stride;
	fmt->format_is_float = is_float;
	return true;
}

void asio_format_convert_to_float(const asio_sample_format *fmt, const void *src, float *dst, int samps)
{
	if (!fmt || !src || !dst || samps <= 0) {
		return;
	}
	obs_asio_format_convert_to_float((int32_t)fmt->asio_type, (const uint8_t *)src, dst, (int32_t)samps);
}

void asio_format_convert_from_float(const asio_sample_format *fmt, const float *src, void *dst, int samps)
{
	if (!fmt || !src || !dst || samps <= 0) {
		return;
	}
	obs_asio_format_convert_from_float((int32_t)fmt->asio_type, src, (uint8_t *)dst, (int32_t)samps);
}

void asio_format_clear(const asio_sample_format *fmt, void *dst, int samps)
{
	if (!fmt || !dst || samps <= 0) {
		return;
	}
	obs_asio_format_clear((int32_t)fmt->asio_type, (uint8_t *)dst, (int32_t)samps);
}
