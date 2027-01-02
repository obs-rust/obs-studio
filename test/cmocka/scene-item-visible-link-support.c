/* The scene item state slot accessor for standalone Rust-static scene
 * consumers: the Rust owner of an item's user visibility, removed flag and
 * active reference count (#7704) reaches the item's state through it. */
#include "libobs/obs-scene-item-state-fields.c.h"
