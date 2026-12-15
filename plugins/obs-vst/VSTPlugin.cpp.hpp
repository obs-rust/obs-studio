/*****************************************************************************
Copyright (C) 2016-2017 by Colin Edwards.
Additional Code Copyright (C) 2016-2017 by c3r1c3 <c3r1c3@nevermindonline.com>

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
*****************************************************************************/

#include "plugins/obs-vst/build/obs-vst.pch.hpp"

intptr_t VSTPlugin::hostCallback_static(AEffect *effect, int32_t opcode, int32_t index, intptr_t value, void *ptr,
					float opt)
{
	UNUSED_PARAMETER(opt);

	VSTPlugin *plugin = nullptr;
	if (effect && effect->user) {
		plugin = static_cast<VSTPlugin *>(effect->user);
	}

	switch (opcode) {
	case audioMasterVersion:
		return (intptr_t)2400;

	case audioMasterGetCurrentProcessLevel:
		return 1;

	// We always replace, never accumulate
	case audioMasterWillReplaceOrAccumulate:
		return 1;

	case audioMasterGetSampleRate:
		if (plugin) {
			return (intptr_t)plugin->GetSampleRate();
		}
		return 0;

	case audioMasterGetVendorString:
		strncpy((char *)ptr, "OBS Studio", 11);
		return 1;

	case audioMasterGetTime:
		if (plugin) {
			return (intptr_t)plugin->GetTimeInfo();
		}
		return 0;

	// index: width, value: height
	case audioMasterSizeWindow:
		if (plugin && plugin->editorWidget) {
			plugin->editorWidget->handleResizeRequest(index, static_cast<int>(value));
		}
		return 1;

	default:
		return 0;
	}
}

VstTimeInfo *VSTPlugin::GetTimeInfo()
{
	mTimeInfo.nanoSeconds = static_cast<double>(os_gettime_ns() / 1000000);
	return &mTimeInfo;
}

float VSTPlugin::GetSampleRate()
{
	return static_cast<float>(mTimeInfo.sampleRate);
}

VSTPlugin::VSTPlugin(obs_source_t *sourceContext)
	: sourceContext{sourceContext},
	  weakSource{obs_source_get_weak_source(sourceContext)}
{
	if (sourceContext) {
		cachedNames.setFilterName(obs_source_get_name(sourceContext));
		signal_handler_t *sh = obs_source_get_signal_handler(sourceContext);
		if (sh) {
			signal_handler_connect(sh, "rename", onFilterRenamed, this);
			filterSignalConnected = true;
		}
	}
}

VSTPlugin::~VSTPlugin()
{
	disconnectSignals();

	unloadEffect();

	cleanupChannelBuffers();

	obs_weak_source_release(weakSource);
}

void VSTPlugin::onFilterRenamed(void *data, calldata_t *cd)
{
	VSTPlugin *self = static_cast<VSTPlugin *>(data);
	const char *newName = calldata_string(cd, "new_name");
	self->cachedNames.setFilterName(newName);
}

void VSTPlugin::onParentRenamed(void *data, calldata_t *cd)
{
	VSTPlugin *self = static_cast<VSTPlugin *>(data);
	const char *newName = calldata_string(cd, "new_name");
	self->cachedNames.setSourceName(newName);
}

void VSTPlugin::attachParent(obs_source_t *parent)
{
	std::lock_guard<std::mutex> lock(signalMutex);
	if (weakParent) {
		obs_source_t *prevParent = obs_weak_source_get_source(weakParent);
		if (prevParent) {
			signal_handler_t *prevSh = obs_source_get_signal_handler(prevParent);
			if (prevSh) {
				signal_handler_disconnect(prevSh, "rename", onParentRenamed, this);
			}
			obs_source_release(prevParent);
		}
		obs_weak_source_release(weakParent);
		weakParent = nullptr;
	}

	if (parent) {
		cachedNames.setSourceName(obs_source_get_name(parent));
		signal_handler_t *sh = obs_source_get_signal_handler(parent);
		if (sh) {
			signal_handler_connect(sh, "rename", onParentRenamed, this);
			weakParent = obs_source_get_weak_source(parent);
		}
	} else {
		cachedNames.clearSourceName();
	}
}

void VSTPlugin::detachParent(obs_source_t *parent)
{
	std::lock_guard<std::mutex> lock(signalMutex);
	if (parent) {
		signal_handler_t *sh = obs_source_get_signal_handler(parent);
		if (sh) {
			signal_handler_disconnect(sh, "rename", onParentRenamed, this);
		}
	}
	if (weakParent) {
		if (!parent) {
			obs_source_t *prevParent = obs_weak_source_get_source(weakParent);
			if (prevParent) {
				signal_handler_t *prevSh = obs_source_get_signal_handler(prevParent);
				if (prevSh) {
					signal_handler_disconnect(prevSh, "rename", onParentRenamed, this);
				}
				obs_source_release(prevParent);
			}
		}
		obs_weak_source_release(weakParent);
		weakParent = nullptr;
	}
	cachedNames.clearSourceName();
}

void VSTPlugin::disconnectSignals()
{
	std::lock_guard<std::mutex> lock(signalMutex);
	if (filterSignalConnected && sourceContext) {
		signal_handler_t *sh = obs_source_get_signal_handler(sourceContext);
		if (sh) {
			signal_handler_disconnect(sh, "rename", onFilterRenamed, this);
		}
		filterSignalConnected = false;
	}
	if (weakParent) {
		obs_source_t *parent = obs_weak_source_get_source(weakParent);
		if (parent) {
			signal_handler_t *sh = obs_source_get_signal_handler(parent);
			if (sh) {
				signal_handler_disconnect(sh, "rename", onParentRenamed, this);
			}
			obs_source_release(parent);
		}
		obs_weak_source_release(weakParent);
		weakParent = nullptr;
	}
}

void VSTPlugin::prepareForDestroy()
{
	disconnectSignals();
	activeEffectSlot.unpublishAndWait();
}

void VSTPlugin::createChannelBuffers(size_t count)
{
	cleanupChannelBuffers();

	int blocksize = BLOCK_SIZE;
	numChannels = std::max((size_t)0, count);

	if (numChannels > 0) {
		inputs = (float **)bzalloc(sizeof(float *) * numChannels);
		outputs = (float **)bzalloc(sizeof(float *) * numChannels);
		channelrefs = (float **)bzalloc(sizeof(float *) * numChannels);
		for (size_t channel = 0; channel < numChannels; channel++) {
			inputs[channel] = (float *)bzalloc(sizeof(float) * static_cast<size_t>(blocksize));
			outputs[channel] = (float *)bzalloc(sizeof(float) * static_cast<size_t>(blocksize));
		}
	}
}

void VSTPlugin::cleanupChannelBuffers()
{
	for (size_t channel = 0; channel < numChannels; channel++) {
		if (inputs && inputs[channel]) {
			bfree(inputs[channel]);
			inputs[channel] = NULL;
		}
		if (outputs && outputs[channel]) {
			bfree(outputs[channel]);
			outputs[channel] = NULL;
		}
	}
	if (inputs) {
		bfree(inputs);
		inputs = NULL;
	}
	if (outputs) {
		bfree(outputs);
		outputs = NULL;
	}
	if (channelrefs) {
		bfree(channelrefs);
		channelrefs = NULL;
	}
	numChannels = 0;
}

void VSTPlugin::loadEffectFromPath(const std::string &path)
{
	if (this->pluginPath.compare(path) != 0) {
		unloadEffect();
		blog(LOG_INFO, "User selected new VST plugin: '%s'", path.c_str());
	}

	if (!effect) {
		// TODO: alert user of error if VST is not available.

		pluginPath = path;

		AEffect *effectTemp = loadEffect();
		if (!effectTemp) {
			blog(LOG_WARNING, "VST Plug-in: Can't load effect!");
			return;
		}

		effect = effectTemp;

		// Check plug-in's magic number
		// If incorrect, then the file either was not loaded properly,
		// is not a real VST plug-in, or is otherwise corrupt.
		if (effect->magic != kEffectMagic) {
			blog(LOG_WARNING, "VST Plug-in's magic number is bad");
			return;
		}

		int maxchans = std::max(effect->numInputs, effect->numOutputs);
		// sanity check
		if (maxchans < 0 || maxchans > 256) {
			blog(LOG_WARNING, "VST Plug-in has invalid number of channels");
			return;
		}

		createChannelBuffers(static_cast<size_t>(maxchans));

		// It is better to invoke this code after checking magic number
		effect->dispatcher(effect, effGetEffectName, 0, 0, effectName, 0);
		effect->dispatcher(effect, effGetVendorString, 0, 0, vendorString, 0);

		// This check logic is refer to open source project : Audacity
		if ((effect->flags & effFlagsIsSynth) || !(effect->flags & effFlagsCanReplacing)) {
			blog(LOG_WARNING, "VST Plug-in can't support replacing. '%s'", path.c_str());
			return;
		}

		// Ask the plugin to identify itself...might be needed for older plugins
		effect->dispatcher(effect, effIdentify, 0, 0, nullptr, 0.0f);

		effect->dispatcher(effect, effOpen, 0, 0, nullptr, 0.0f);

		// Set some default properties
		size_t sampleRate = audio_output_get_sample_rate(obs_get_audio());

		// Initialize time info
		memset(&mTimeInfo, 0, sizeof(mTimeInfo));
		mTimeInfo.sampleRate = static_cast<double>(sampleRate);
		mTimeInfo.nanoSeconds = static_cast<double>(os_gettime_ns() / 1000000);
		mTimeInfo.tempo = 120.0;
		mTimeInfo.timeSigNumerator = 4;
		mTimeInfo.timeSigDenominator = 4;
		mTimeInfo.flags = kVstTempoValid | kVstNanosValid | kVstTransportPlaying;

		effect->dispatcher(effect, effSetSampleRate, 0, 0, nullptr, static_cast<float>(sampleRate));
		int blocksize = BLOCK_SIZE;
		effect->dispatcher(effect, effSetBlockSize, 0, blocksize, nullptr, 0.0f);

		effect->dispatcher(effect, effMainsChanged, 0, 1, nullptr, 0);

		obs_vst::ActiveEffectPayload<AEffect> payload;
		payload.effect = effect;
		payload.inputs = inputs;
		payload.outputs = outputs;
		payload.channelrefs = channelrefs;
		payload.numChannels = numChannels;
		activeEffectSlot.publish(payload);

		if (openInterfaceWhenActive) {
			openEditor();
		}
	}
}

obs_audio_data *VSTPlugin::process(struct obs_audio_data *audio)
{
	if (!audio || audio->frames == 0) {
		return audio;
	}

	auto guard = activeEffectSlot.tryAcquire();
	if (!guard) {
		return audio;
	}

	obs_vst::processAudioBlocks(*guard, audio->data, MAX_AV_PLANES, audio->frames, BLOCK_SIZE);
	return audio;
}

void VSTPlugin::unloadEffect()
{
	closeEditor();

	/* Atomically unpublish and drain any in-flight RT audio callback before
	 * shutting down the effect or unloading the library. */
	activeEffectSlot.unpublishAndWait();

	if (effect) {
		effect->dispatcher(effect, effMainsChanged, 0, 0, nullptr, 0);
		effect->dispatcher(effect, effClose, 0, 0, nullptr, 0.0f);
		effect = nullptr;
	}

	unloadLibrary();

	pluginPath.clear();
}

bool VSTPlugin::isEditorOpen()
{
	return editorWidget ? true : false;
}

void VSTPlugin::onEditorClosed()
{
	if (!editorWidget) {
		return;
	}

	editorWidget->deleteLater();
	editorWidget = nullptr;

	if (effect && editorOpened) {
		editorOpened = false;
		effect->dispatcher(effect, effEditClose, 0, 0, nullptr, 0);
	}

	/* The editor can also be closed with its window's own close button,
	 * which the properties view does not see. Ask it to rebuild once this
	 * close is done: the "Close Plug-in Interface" callback may still be
	 * using the current properties. */
	QMetaObject::invokeMethod(this, &VSTPlugin::refreshProperties, Qt::QueuedConnection);
}

void VSTPlugin::refreshProperties()
{
	/* The filter may be gone by now (removed with the editor open). */
	obs_source_t *source = obs_weak_source_get_source(weakSource);
	if (source) {
		obs_source_update_properties(source);
		obs_source_release(source);
	}
}

void VSTPlugin::openEditor()
{
	if (effect && !editorWidget) {
		// This check logic is refer to open source project : Audacity
		if (!(effect->flags & effFlagsHasEditor)) {
			blog(LOG_WARNING, "VST Plug-in: Can't support edit feature. '%s'", pluginPath.c_str());
			return;
		}

		editorOpened = true;
		editorWidget = new EditorWidget(nullptr, this);
		editorWidget->buildEffectContainer(effect);

		const std::string title = cachedNames.formatEditorTitle(effectName);
		editorWidget->setWindowTitle(QString::fromUtf8(title.c_str()));
		editorWidget->show();
	}
}

void VSTPlugin::closeEditor()
{
	if (editorWidget) {
		editorWidget->close();
	}
}

std::string VSTPlugin::getEffectPath()
{
	return pluginPath;
}

std::string VSTPlugin::getChunk()
{
	if (!effect) {
		return "";
	}

	if (effect->flags & effFlagsProgramChunks) {
		void *buf = nullptr;

		intptr_t chunkSize = effect->dispatcher(effect, effGetChunk, 1, 0, &buf, 0.0);

		QByteArray data = QByteArray((char *)buf, chunkSize);
		return QString(data.toBase64()).toStdString();
	} else {
		std::vector<float> params;
		for (int i = 0; i < effect->numParams; i++) {
			float parameter = effect->getParameter(effect, i);
			params.push_back(parameter);
		}

		const char *bytes = reinterpret_cast<const char *>(&params[0]);
		QByteArray data = QByteArray(bytes, (int)(sizeof(float) * params.size()));
		std::string encoded = QString(data.toBase64()).toStdString();
		return encoded;
	}
}

void VSTPlugin::setChunk(const std::string &data)
{
	if (!effect) {
		return;
	}

	if (effect->flags & effFlagsProgramChunks) {
		QByteArray base64Data = QByteArray(data.c_str(), (int)data.length());
		QByteArray chunkData = QByteArray::fromBase64(base64Data);
		void *buf = nullptr;
		buf = chunkData.data();
		effect->dispatcher(effect, effSetChunk, 1, chunkData.length(), buf, 0);
	} else {
		QByteArray base64Data = QByteArray(data.c_str(), (int)data.length());
		QByteArray paramData = QByteArray::fromBase64(base64Data);

		const char *p_chars = paramData.data();
		const float *p_floats = reinterpret_cast<const float *>(p_chars);

		const size_t size = static_cast<size_t>(paramData.length()) / sizeof(float);

		std::vector<float> params(p_floats, p_floats + size);

		if (params.size() != (size_t)effect->numParams) {
			return;
		}

		for (int i = 0; i < effect->numParams; i++) {
			effect->setParameter(effect, i, params[static_cast<size_t>(i)]);
		}
	}
}

void VSTPlugin::setProgram(const int programNumber)
{
	if (programNumber < effect->numPrograms) {
		effect->dispatcher(effect, effSetProgram, 0, programNumber, NULL, 0.0f);
	} else {
		blog(LOG_ERROR, "Failed to load program, number was outside possible program range.");
	}
}

int VSTPlugin::getProgram()
{
	return static_cast<int>(effect->dispatcher(effect, effGetProgram, 0, 0, NULL, 0.0f));
}
