/* Oracle for the first slice of the OpenGL backend port (obs-rust/obs-studio#7697).
 *
 * gl-subsystem.c.h and gl-nix.c.h cannot be compiled whole here: they need
 * the GL, EGL and X11 headers. build.rs copies the original lines of the
 * identity functions and of init_winsys() verbatim into OUT_DIR. */
#include <stdbool.h>
#include <stddef.h>

#include "graphics/graphics.h"
#include "obs-nix-platform.h"

const char *oracle_gl_device_get_name(void);
int oracle_gl_device_get_type(void);
const char *oracle_gl_device_preprocessor_name(void);
int oracle_gl_init_winsys(int platform, bool wayland);

#define device_get_name oracle_gl_device_get_name
#define device_get_type oracle_gl_device_get_type
#define device_preprocessor_name oracle_gl_device_preprocessor_name
#include "opengl-identity.inc"

/* init_winsys() calls the getters below and keeps the table it gets. */
struct gl_winsys_vtable {
	int layer;
};

static const struct gl_winsys_vtable *gl_x11_egl_get_winsys_vtable(void)
{
	static const struct gl_winsys_vtable x11 = {1};
	return &x11;
}

static const struct gl_winsys_vtable *gl_wayland_egl_get_winsys_vtable(void)
{
	static const struct gl_winsys_vtable wayland = {2};
	return &wayland;
}

static _Thread_local enum obs_nix_platform_type oracle_gl_platform;
static _Thread_local const struct gl_winsys_vtable *gl_vtable;

/* Asserts off, as in a release build: tests/opengl/winsys.rs says what that
 * leaves for an unknown platform. */
#undef assert
#define assert(condition) ((void)0)
#undef blog
#define blog(...) ((void)0)
#define obs_get_nix_platform() oracle_gl_platform

#undef ENABLE_WAYLAND
#define init_winsys init_winsys_x11_only
#include "opengl-init-winsys.inc"
#undef init_winsys

#define ENABLE_WAYLAND
#define init_winsys init_winsys_wayland
#include "opengl-init-winsys.inc"
#undef init_winsys

int oracle_gl_init_winsys(int platform, bool wayland)
{
	oracle_gl_platform = (enum obs_nix_platform_type)platform;
	gl_vtable = NULL;
	if (wayland)
		init_winsys_wayland();
	else
		init_winsys_x11_only();
	return gl_vtable ? gl_vtable->layer : 0;
}
