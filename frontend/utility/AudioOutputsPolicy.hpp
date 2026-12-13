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

#include <string>
#include <vector>

/* Host-neutral, libobs-free discovery and config policy for the
 * Tools -> Low-Latency Audio Outputs dialog (#6433). */
namespace AudioOutputsPolicy {

struct OutputBackendOption {
	std::string outputId;
	std::string label;
};

inline std::vector<OutputBackendOption> AvailableOutputs(bool hasPipeWireOutput, bool hasJackOutput)
{
	std::vector<OutputBackendOption> list;
	if (hasPipeWireOutput) {
		list.push_back(OutputBackendOption{"pipewire_audio_output", "PipeWire Audio Output"});
	}
	if (hasJackOutput) {
		list.push_back(OutputBackendOption{"jack_output", "JACK Audio Output"});
	}
	return list;
}

inline std::string PickSelectedOutput(const std::vector<OutputBackendOption> &options, const std::string &savedId)
{
	if (options.empty()) {
		return {};
	}
	for (const auto &opt : options) {
		if (opt.outputId == savedId) {
			return opt.outputId;
		}
	}
	return options.front().outputId;
}

inline std::string ConfigKeyForOutput(const std::string &outputId)
{
	if (outputId == "pipewire_audio_output") {
		return "PipeWireAudioOutputSettings";
	}
	if (outputId == "jack_output") {
		return "JackAudioOutputSettings";
	}
	return "LowLatencyAudioOutputSettings_" + outputId;
}

inline std::string FormatActiveOutputLabel(const std::string &outputId, bool active)
{
	if (!active || outputId.empty()) {
		return {};
	}
	if (outputId == "pipewire_audio_output") {
		return "PipeWire Audio Output (active)";
	}
	if (outputId == "jack_output") {
		return "JACK Audio Output (active)";
	}
	return outputId + " (active)";
}

} // namespace AudioOutputsPolicy
