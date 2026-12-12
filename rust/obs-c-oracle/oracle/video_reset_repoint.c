/* Test-only oracle for libobs/obs-video-reset-repoint.c.h (#6468).
 *
 * The Cargo tests link the Rust shims without libobs, so the C side of the
 * module has to exist here: the real field adapters, included straight from
 * libobs so they are the same code production compiles, and the core global
 * they read through. Everything else the shims call is already Rust — the
 * canvas references and video getter from obs-core, the encoder references
 * and rebind from obs-encoder and obs-output, the starting query from
 * obs-output — so nothing is stood in for. Tier 1 drives the safe core
 * through its own `Videos`, so no test reaches this file; it answers the
 * link. */

/* The adapters read the core through this global. Nothing here builds a core,
 * so it stays empty and unread: the original's caller is the only user. */
struct obs_core *obs;

#include "libobs/obs-video-reset-repoint-fields.c.h"
