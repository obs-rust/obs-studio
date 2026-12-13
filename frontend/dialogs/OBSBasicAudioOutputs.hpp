/******************************************************************************
    Copyright (C) 2026 by the obs-rust contributors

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

#pragma once

#include "frontend/utility/AudioBackendInfo.hpp"
#include "frontend/utility/AudioOutputsPolicy.hpp"

#include <obs.hpp>
#include <properties-view.hpp>
#include <qt-wrappers.hpp>
#include <util/config-file.h>

#include <QComboBox>
#include <QDialog>
#include <QHBoxLayout>
#include <QLabel>
#include <QPushButton>
#include <QVBoxLayout>

#include <string>
#include <vector>

/* Backend-agnostic Tools -> Low-Latency Audio Outputs dialog (#6433).
 *
 * Probes pipewire_audio_output and jack_output at runtime (zero platform
 * #ifdefs), lets users configure properties via OBSPropertiesView, start/stop
 * the output, persist settings into the active profile config, and reports
 * live status to AudioBackendInfo. */
class OBSBasicAudioOutputsDialog : public QDialog {
public:
	OBSBasicAudioOutputsDialog(QWidget *parent, config_t *profileConfig,
				   const std::vector<AudioOutputsPolicy::OutputBackendOption> &options)
		: QDialog(parent),
		  config(profileConfig),
		  backends(options)
	{
		setWindowTitle(QTStr("Basic.Tools.LowLatencyAudioOutputs"));
		setWindowFlags(windowFlags() & ~Qt::WindowContextHelpButtonHint);
		resize(520, 420);

		auto *root = new QVBoxLayout(this);

		auto *topRow = new QHBoxLayout();
		auto *backendLabel = new QLabel(QTStr("Basic.Settings.Audio.Backend"), this);
		backendCombo = new QComboBox(this);
		for (const auto &opt : backends) {
			backendCombo->addItem(QT_UTF8(opt.label.c_str()), QT_UTF8(opt.outputId.c_str()));
		}
		topRow->addWidget(backendLabel);
		topRow->addWidget(backendCombo, 1);
		root->addLayout(topRow);

		propertiesHost = new QVBoxLayout();
		root->addLayout(propertiesHost, 1);

		statusLabel = new QLabel(this);
		root->addWidget(statusLabel);

		auto *btnRow = new QHBoxLayout();
		toggleButton = new QPushButton(this);
		auto *closeButton = new QPushButton(QTStr("Close"), this);
		btnRow->addWidget(toggleButton);
		btnRow->addStretch(1);
		btnRow->addWidget(closeButton);
		root->addLayout(btnRow);

		const char *savedId = config ? config_get_string(config, "AudioOutputs", "SelectedBackend") : nullptr;
		const std::string chosen = AudioOutputsPolicy::PickSelectedOutput(backends, savedId ? savedId : "");
		const int idx = backendCombo->findData(QT_UTF8(chosen.c_str()));
		backendCombo->setCurrentIndex(idx >= 0 ? idx : 0);

		LoadSelectedOutput();

		connect(backendCombo, &QComboBox::currentIndexChanged, this, [this](int) { SwitchBackend(); });
		connect(toggleButton, &QPushButton::clicked, this, [this]() { ToggleRunning(); });
		connect(closeButton, &QPushButton::clicked, this, &QDialog::accept);
	}

	~OBSBasicAudioOutputsDialog() override { ShutdownOutput(); }

	void ShutdownOutput()
	{
		if (output) {
			if (obs_output_active(output)) {
				obs_output_stop(output);
			}
			obs_output_release(output);
			output = nullptr;
		}
		AudioBackendInfo::SetActiveLowLatencyOutput("", false);
		UpdateStatusUi();
	}

private:
	void SaveCurrentSettings()
	{
		if (!config || currentOutputId.empty() || !settings) {
			return;
		}
		config_set_string(config, "AudioOutputs", "SelectedBackend", currentOutputId.c_str());
		const std::string key = AudioOutputsPolicy::ConfigKeyForOutput(currentOutputId);
		const char *json = obs_data_get_json(settings);
		if (json) {
			config_set_string(config, "AudioOutputs", key.c_str(), json);
		}
		config_save_safe(config, "tmp", nullptr);
	}

	OBSData LoadSavedSettings(const std::string &outputId)
	{
		if (config && !outputId.empty()) {
			const std::string key = AudioOutputsPolicy::ConfigKeyForOutput(outputId);
			const char *json = config_get_string(config, "AudioOutputs", key.c_str());
			if (json && *json) {
				obs_data_t *parsed = obs_data_create_from_json(json);
				if (parsed) {
					OBSData saved(parsed);
					obs_data_release(parsed);
					return saved;
				}
			}
		}
		obs_data_t *defaults = obs_output_defaults(outputId.c_str());
		if (defaults) {
			OBSData withDefaults(defaults);
			obs_data_release(defaults);
			return withDefaults;
		}
		OBSDataAutoRelease empty = obs_data_create();
		return OBSData(empty);
	}

	void RebuildPropertiesView()
	{
		if (propertiesView) {
			propertiesHost->removeWidget(propertiesView);
			delete propertiesView;
			propertiesView = nullptr;
		}
		if (currentOutputId.empty() || !settings) {
			return;
		}
		propertiesView = new OBSPropertiesView(settings, currentOutputId.c_str(),
						       (PropertiesReloadCallback)obs_get_output_properties, 170);
		propertiesHost->addWidget(propertiesView);
		connect(propertiesView, &OBSPropertiesView::Changed, this, [this]() {
			if (output) {
				obs_output_update(output, settings);
			}
			SaveCurrentSettings();
		});
	}

	void LoadSelectedOutput()
	{
		const std::string newId = backendCombo->currentData().toString().toStdString();
		if (newId.empty()) {
			return;
		}
		currentOutputId = newId;
		settings = LoadSavedSettings(currentOutputId);
		output = obs_output_create(currentOutputId.c_str(), currentOutputId.c_str(), settings, nullptr);
		RebuildPropertiesView();
		UpdateStatusUi();
	}

	void SwitchBackend()
	{
		SaveCurrentSettings();
		ShutdownOutput();
		LoadSelectedOutput();
		SaveCurrentSettings();
	}

	void ToggleRunning()
	{
		if (!output) {
			return;
		}
		if (obs_output_active(output)) {
			obs_output_stop(output);
			AudioBackendInfo::SetActiveLowLatencyOutput("", false);
		} else {
			obs_output_update(output, settings);
			SaveCurrentSettings();
			if (obs_output_start(output)) {
				AudioBackendInfo::SetActiveLowLatencyOutput(currentOutputId.c_str(), true);
			} else {
				AudioBackendInfo::SetActiveLowLatencyOutput("", false);
			}
		}
		UpdateStatusUi();
	}

	void UpdateStatusUi()
	{
		const bool active = output && obs_output_active(output);
		if (toggleButton) {
			toggleButton->setText(active ? QTStr("Stop") : QTStr("Start"));
		}
		if (statusLabel) {
			const std::string label =
				active ? AudioOutputsPolicy::FormatActiveOutputLabel(currentOutputId, true)
				       : "Inactive";
			statusLabel->setText(QT_UTF8(label.c_str()));
		}
	}

	config_t *config = nullptr;
	std::vector<AudioOutputsPolicy::OutputBackendOption> backends;
	std::string currentOutputId;
	OBSData settings;
	obs_output_t *output = nullptr;

	QComboBox *backendCombo = nullptr;
	QVBoxLayout *propertiesHost = nullptr;
	OBSPropertiesView *propertiesView = nullptr;
	QLabel *statusLabel = nullptr;
	QPushButton *toggleButton = nullptr;
};
