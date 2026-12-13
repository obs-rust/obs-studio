#include "../utility/AudioOutputsPolicy.hpp"

#include <cassert>
#include <string>

int main()
{
	using namespace AudioOutputsPolicy;

	// Neither output loaded -> Tools menu entry is not shown.
	{
		const auto none = AvailableOutputs(false, false);
		assert(none.empty());
		assert(PickSelectedOutput(none, "pipewire_audio_output").empty());
	}

	// Both PipeWire and JACK outputs loaded -> PipeWire first, JACK second.
	{
		const auto both = AvailableOutputs(true, true);
		assert(both.size() == 2);
		assert(both[0].outputId == "pipewire_audio_output");
		assert(both[1].outputId == "jack_output");
		assert(PickSelectedOutput(both, "") == "pipewire_audio_output");
		assert(PickSelectedOutput(both, "jack_output") == "jack_output");
		assert(PickSelectedOutput(both, "unknown_output") == "pipewire_audio_output");
	}

	// Only JACK loaded -> falls back cleanly to jack_output.
	{
		const auto jackOnly = AvailableOutputs(false, true);
		assert(jackOnly.size() == 1);
		assert(PickSelectedOutput(jackOnly, "pipewire_audio_output") == "jack_output");
	}

	// Config key mapping and active telemetry formatting.
	assert(ConfigKeyForOutput("pipewire_audio_output") == "PipeWireAudioOutputSettings");
	assert(ConfigKeyForOutput("jack_output") == "JackAudioOutputSettings");
	assert(FormatActiveOutputLabel("pipewire_audio_output", true) == "PipeWire Audio Output (active)");
	assert(FormatActiveOutputLabel("jack_output", true) == "JACK Audio Output (active)");
	assert(FormatActiveOutputLabel("pipewire_audio_output", false).empty());

	return 0;
}
