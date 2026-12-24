#pragma once

#include <obs.hpp>

#include <string>

/* Undo and Redo of a source the Add Source dialog created
 * (OBSBasicSourceSelect::createNew, obs-rust/obs-studio#7651). Undo removes
 * the source by the UUID it had when the dialog created it, so Redo has to
 * bring it back with that UUID, or the next Undo finds nothing to remove. */

/* The redo data for a new source: its save data (obs_save_source, UUID
 * included), plus the scene item's "item_id" and "visible". */
std::string SourceCreateRedoData(obs_source_t *source, obs_sceneitem_t *item, bool visible);

/* Undo: removes the source with this UUID, if it still exists. */
void SourceCreateUndo(const std::string &uuid);

/* Redo: restores the source from its redo data (obs_load_source), with the
 * UUID it was created with. nullptr when it cannot. */
OBSSource SourceCreateRedo(const std::string &data);
