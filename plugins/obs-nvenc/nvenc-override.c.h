#include "plugins/obs-nvenc/build/obs-nvenc-override.pch.h"

bool nvenc_lookahead_enabled(bool preset_enables, bool explicit_setting, bool setting_on)
{
	if (explicit_setting)
		return setting_on;
	return setting_on || preset_enables;
}

bool nvenc_lookahead_force_off(bool explicit_setting, bool setting_on)
{
	return explicit_setting && !setting_on;
}

int nvenc_bframes_for_uhq(bool uhq, int bframes)
{
	if (uhq && bframes < 4)
		return 4;
	return bframes;
}

int nvenc_output_delay(unsigned int buf_count, int frame_interval_p, bool lookahead)
{
	const int ring = (int)buf_count - 1;
	if (lookahead)
		return ring;
	const int minigop = frame_interval_p + 2;
	return minigop < ring ? minigop : ring;
}

struct nvenc_mastering_primaries nvenc_mastering_primaries_p3d65(void)
{
	struct nvenc_mastering_primaries p;
	p.red.x = 34000;
	p.red.y = 16000;
	p.green.x = 13250;
	p.green.y = 34500;
	p.blue.x = 7500;
	p.blue.y = 3000;
	p.white.x = 15635;
	p.white.y = 16450;
	return p;
}
