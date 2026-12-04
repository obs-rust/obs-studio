#include "libobs/build/libobs.pch.h"

bool obs_hotkey_inject_entry_strict(const void *core);
void obs_hotkey_inject_entry_binding_inject(obs_hotkey_binding_t *binding, obs_key_combination_t hotkey, bool pressed,
					    bool strict);

bool obs_hotkey_inject_entry_strict(const void *core)
{
	const struct obs_core *context = core;
	return context->hotkeys.strict_modifiers;
}

void obs_hotkey_inject_entry_binding_inject(obs_hotkey_binding_t *binding, obs_key_combination_t hotkey, bool pressed,
					    bool strict)
{
	obs_hotkey_binding_inject(binding, hotkey, pressed, strict);
}
