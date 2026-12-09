/******************************************************************************
    Copyright (C) 2022-2026 pkv <pkv@obsproject.com>

    This file is part of asio-output-ui which requires win-asio.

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

#include "plugins/asio-output-ui/build/asio-output-ui.pch.hpp"

OBS_DECLARE_MODULE()
OBS_MODULE_USE_DEFAULT_LOCALE("asio-output-ui", "en-US")

struct asio_ui_output {
	bool enabled;
	obs_output_t *output;
	OBSData settings;
};

bool output_running = false;
std::string g_currentDeviceName;

namespace {
constexpr int kMaxASIODeviceChannels = 32;
struct asio_ui_output asio_ui_context = {0};
ASIOSettingsDialog *settingsDialog_ = nullptr;
} // namespace

OBSData load_settings()
{
	BPtr<char> path = obs_module_get_config_path(obs_current_module(), "asioOutputProps.json");
	BPtr<char> jsonData = os_quick_read_utf8_file(path);
	if (!!jsonData) {
		obs_data_t *data = obs_data_create_from_json(jsonData);
		OBSData dataRet(data);
		obs_data_release(data);
		return dataRet;
	}
	return nullptr;
}

void save_default_settings(obs_data_t *settings)
{
	BPtr<char> modulePath = obs_module_get_config_path(obs_current_module(), "");
	os_mkdirs(modulePath);
	BPtr<char> path = obs_module_get_config_path(obs_current_module(), "asioOutputProps.json");
	obs_data_t *data = obs_data_create();
	obs_data_set_string(data, "device_name", obs_data_get_string(settings, "device_name"));
	for (int i = 0; i < kMaxASIODeviceChannels; i++) {
		char key[32];
		snprintf(key, sizeof(key), "device_ch%d", i);
		obs_data_set_int(data, key, -1);
	}
	obs_data_save_json_safe(data, path, "tmp", "bak");
	obs_data_release(data);
}

void output_stop()
{
	if (asio_ui_context.output) {
		obs_output_stop(asio_ui_context.output);
	}
	output_running = false;
}

bool output_stop_and_wait()
{
	if (!asio_ui_context.output) {
		output_running = false;
		return true;
	}

	obs_output_stop(asio_ui_context.output);

	for (int count = 300; count > 0; --count) {
		if (!obs_output_active(asio_ui_context.output)) {
			output_running = false;
			return true;
		}

		os_sleep_ms(10);
	}

	output_running = obs_output_active(asio_ui_context.output);
	return !output_running;
}

void output_start()
{
	if (asio_ui_context.output != nullptr) {
		output_running = obs_output_start(asio_ui_context.output);
		if (!output_running) {
			output_stop();
		}
	}
}

void addOutputUI(void)
{
	QAction *action = (QAction *)obs_frontend_add_tools_menu_qaction(obs_module_text("AsioOutput.Menu"));

	QMainWindow *mainWindow = (QMainWindow *)obs_frontend_get_main_window();

	obs_frontend_push_ui_translation(obs_module_get_string);
	settingsDialog_ = new ASIOSettingsDialog(mainWindow, asio_ui_context.output, asio_ui_context.settings);
	obs_frontend_pop_ui_translation();

	auto cb = []() {
		settingsDialog_->showHideDialog(asio_ui_context.enabled);
	};

	action->connect(action, &QAction::triggered, cb);
}

static void asio_ui_obs_event(enum obs_frontend_event event, void *)
{
	if (event == OBS_FRONTEND_EVENT_FINISHED_LOADING) {
		if (asio_ui_context.settings) {
			const char *device = obs_data_get_string(asio_ui_context.settings, "device_name");
			if (device && *device) {
				g_currentDeviceName = device;
				if (!output_running) {
					output_start();
				}
			}
		}
	} else if (event == OBS_FRONTEND_EVENT_EXIT || event == OBS_FRONTEND_EVENT_SCRIPTING_SHUTDOWN) {
		if (asio_ui_context.output && obs_output_active(asio_ui_context.output)) {
			if (!output_stop_and_wait()) {
				blog(LOG_ERROR, "[asio_output_ui] Timed out while "
						"stopping output during shutdown");
			}
		} else {
			output_running = false;
		}
	}
}

bool obs_module_load(void)
{
	if (obs_frontend_is_safe_mode_enabled()) {
		blog(LOG_INFO, "ASIO plugin disabled in safe mode");
		return false;
	}
	return true;
}

void obs_module_unload(void)
{
	if (output_running) {
		output_stop();
	}

	if (asio_ui_context.output) {
		obs_output_release(asio_ui_context.output);
		asio_ui_context.output = nullptr;
	}

	asio_ui_context.settings = nullptr;
	obs_frontend_remove_event_callback(asio_ui_obs_event, nullptr);
}

void obs_module_post_load(void)
{
	if (!obs_get_module("win-asio")) {
		return;
	}

	asio_ui_context.settings = load_settings();
	obs_output_t *const output = obs_output_create("asio_output", "asio_output", asio_ui_context.settings, NULL);
	if (output != nullptr) {
		asio_ui_context.enabled = true;
		asio_ui_context.output = output;

		if (!asio_ui_context.settings) {
			obs_data_t *settings = obs_output_get_settings(output);
			asio_ui_context.settings = settings;
			obs_data_release(settings);
			save_default_settings(asio_ui_context.settings);
		}
		addOutputUI();
		obs_frontend_add_event_callback(asio_ui_obs_event, nullptr);
	} else {
		blog(LOG_INFO, "Failed to create ASIO output");
		addOutputUI();
	}
}
