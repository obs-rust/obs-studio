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

#ifndef OBS_STUDIO_VSTPLUGIN_H
#define OBS_STUDIO_VSTPLUGIN_H

#define BLOCK_SIZE 512

#include <mutex>
#include <atomic>
#include <string>
#include <QDirIterator>
#include <obs-module.h>
#include "aeffectx.h"
#include "vst-plugin-callbacks.hpp"
#include "VstHotPath.hpp"
#include "EditorWidget.h"

#include "vst-platform-types.hpp"

class EditorWidget;

class VSTPlugin : public QObject {
	Q_OBJECT

	/* Lock-free audio-thread reader slot; published only when effect and
	 * buffers are ready, and drained before teardown in unloadEffect(). */
	obs_vst::VstActiveEffectSlot<AEffect> activeEffectSlot;
	AEffect *effect = nullptr;
	obs_source_t *sourceContext;
	obs_weak_source_t *weakSource = nullptr;
	std::string pluginPath;

	float **inputs = nullptr;
	float **outputs = nullptr;
	float **channelrefs = nullptr;
	size_t numChannels = 0;
	void createChannelBuffers(size_t count);
	void cleanupChannelBuffers();

	EditorWidget *editorWidget = nullptr;
	bool editorOpened = false;

	AEffect *loadEffect();

	obs_vst::VstCachedNames cachedNames;
	std::mutex signalMutex;
	obs_weak_source_t *weakParent = nullptr;
	bool filterSignalConnected = false;

	static void onFilterRenamed(void *data, calldata_t *cd);
	static void onParentRenamed(void *data, calldata_t *cd);
	void disconnectSignals();

	char effectName[64] = {};
	// Remove below... or comment out
	char vendorString[64] = {};

	VstTimeInfo mTimeInfo = {};

#include "vst-module-members.inc"

	void unloadLibrary();

	static intptr_t hostCallback_static(AEffect *effect, int32_t opcode, int32_t index, intptr_t value, void *ptr,
					    float opt);
	VstTimeInfo *GetTimeInfo();
	float GetSampleRate();
	void refreshProperties();

public:
	VSTPlugin(obs_source_t *sourceContext);
	~VSTPlugin();
	void loadEffectFromPath(const std::string &path);
	void unloadEffect();
	void attachParent(obs_source_t *parent);
	void detachParent(obs_source_t *parent);
	void prepareForDestroy();
	std::string getEffectPath();
	std::string getChunk();
	void setChunk(const std::string &data);
	void setProgram(const int programNumber);
	int getProgram();
	obs_audio_data *process(struct obs_audio_data *audio);
	bool openInterfaceWhenActive = false;
	bool vstLoaded();

	bool isEditorOpen();
	void onEditorClosed();

public slots:
	void openEditor();
	void closeEditor();
};

#endif // OBS_STUDIO_VSTPLUGIN_H
