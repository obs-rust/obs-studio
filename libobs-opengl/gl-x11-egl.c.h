/******************************************************************************
    Copyright (C) 2019 by Ivan Avdeev <me@w23.ru>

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
******************************************************************************/

/* GL context initialization using EGL instead of GLX
 * Which is essential for improved and more performant screen grabbing and
 * VA-API feeding techniques.
 *
 * Note: most of x11-related functionality was taken from gl-x11.c
 */

#include "libobs-opengl/build/opengl-nix.pch.h"

typedef EGLDisplay(EGLAPIENTRYP PFNEGLGETPLATFORMDISPLAYEXTPROC)(EGLenum platform, void *native_display,
								 const EGLint *attrib_list);

static const int ctx_attribs[] = {
#ifdef _DEBUG
	EGL_CONTEXT_OPENGL_DEBUG,
	EGL_TRUE,
#endif
	EGL_CONTEXT_OPENGL_PROFILE_MASK,
	EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
	EGL_CONTEXT_MAJOR_VERSION,
	3,
	EGL_CONTEXT_MINOR_VERSION,
	3,
	EGL_NONE,
};

static int ctx_pbuffer_attribs[] = {EGL_WIDTH, 2, EGL_HEIGHT, 2, EGL_NONE};

static const EGLint ctx_config_attribs[] = {EGL_STENCIL_SIZE,
					    0,
					    EGL_DEPTH_SIZE,
					    0,
					    EGL_BUFFER_SIZE,
					    24,
					    EGL_ALPHA_SIZE,
					    0,
					    EGL_RENDERABLE_TYPE,
					    EGL_OPENGL_BIT,
					    EGL_SURFACE_TYPE,
					    EGL_WINDOW_BIT | EGL_PBUFFER_BIT,
					    EGL_NONE};

struct gl_windowinfo {
	bool interval_set;
	/* Windows in X11 are defined with integers (XID).
	 * xcb_window_t is a define for this... they are
	 * compatible with Xlib as well.
	 */
	xcb_window_t window;
	xcb_colormap_t colormap;
	EGLSurface surface;
	uint32_t width, height;
	unsigned geometry_generation;
	/* The owner asks gs_is_present_ready() before it draws, so a present
	 * may return before its swap has. */
	bool asks_ready;
	/* No present thread could be made: present on the graphics thread. */
	bool presents_inline;
	struct gl_presenter *presenter;
};

struct gl_platform {
	unsigned geometry_generation;
	Display *xdisplay;
	EGLDisplay edisplay;
	EGLConfig config;
	EGLContext context;
	EGLSurface pbuffer;
	/* The surface the graphics context draws to. */
	EGLSurface draw_surface;
	bool close_xdisplay;
	int drm_fd;
};

/* The following utility function is copied verbatim from GLX code. */

static xcb_get_geometry_reply_t *get_window_geometry(xcb_connection_t *xcb_conn, xcb_drawable_t drawable)
{
	xcb_get_geometry_cookie_t cookie;
	xcb_generic_error_t *error;
	xcb_get_geometry_reply_t *reply;

	cookie = xcb_get_geometry(xcb_conn, drawable);
	reply = xcb_get_geometry_reply(xcb_conn, cookie, &error);

	if (error) {
		blog(LOG_ERROR, "Failed to fetch parent window geometry!");
		free(error);
		free(reply);
		return 0;
	}

	return reply;
}

static const char *get_egl_error_string2(const EGLint error)
{
	switch (error) {
#define OBS_EGL_CASE_ERROR(e) \
	case e:               \
		return #e;
		OBS_EGL_CASE_ERROR(EGL_SUCCESS)
		OBS_EGL_CASE_ERROR(EGL_NOT_INITIALIZED)
		OBS_EGL_CASE_ERROR(EGL_BAD_ACCESS)
		OBS_EGL_CASE_ERROR(EGL_BAD_ALLOC)
		OBS_EGL_CASE_ERROR(EGL_BAD_ATTRIBUTE)
		OBS_EGL_CASE_ERROR(EGL_BAD_CONTEXT)
		OBS_EGL_CASE_ERROR(EGL_BAD_CONFIG)
		OBS_EGL_CASE_ERROR(EGL_BAD_CURRENT_SURFACE)
		OBS_EGL_CASE_ERROR(EGL_BAD_DISPLAY)
		OBS_EGL_CASE_ERROR(EGL_BAD_SURFACE)
		OBS_EGL_CASE_ERROR(EGL_BAD_MATCH)
		OBS_EGL_CASE_ERROR(EGL_BAD_PARAMETER)
		OBS_EGL_CASE_ERROR(EGL_BAD_NATIVE_PIXMAP)
		OBS_EGL_CASE_ERROR(EGL_BAD_NATIVE_WINDOW)
		OBS_EGL_CASE_ERROR(EGL_CONTEXT_LOST)
#undef OBS_EGL_CASE_ERROR
	default:
		return "Unknown";
	}
}

static const char *get_egl_error_string(void)
{
	return get_egl_error_string2(eglGetError());
}

/*
 * One swap chain's eglSwapBuffers(), on a thread of its own, so that a window
 * whose present blocks (a compositor throttling an occluded window can hold it
 * for a second) holds back that window and not the graphics thread (#7275).
 *
 * A surface is current to one thread at a time: the graphics context lets it
 * go before it hands it over, and takes it again once the swap has returned.
 * Until then gs_is_present_ready() says no, and the display skips the frame.
 */
struct gl_presenter {
	pthread_t thread;
	pthread_mutex_t mutex;
	pthread_cond_t cond;
	EGLDisplay display;
	EGLSurface surface;
	/* Shares the graphics context's objects, for the fence. */
	EGLContext context;
	/* Passed once the graphics context's drawing of the frame is done. */
	GLsync drawn;
	/* A swap has been handed over and has not returned. */
	bool busy;
	bool stop;
};

static void gl_x11_egl_presenter_swap(struct gl_presenter *presenter)
{
	if (!eglMakeCurrent(presenter->display, presenter->surface, presenter->surface, presenter->context)) {
		blog(LOG_ERROR, "Failed to make the present context current: %s", get_egl_error_string());
		return;
	}

	if (eglSwapInterval(presenter->display, 0) == EGL_FALSE)
		blog(LOG_ERROR, "eglSwapInterval failed");

	if (presenter->drawn)
		glWaitSync(presenter->drawn, 0, GL_TIMEOUT_IGNORED);

	if (!eglSwapBuffers(presenter->display, presenter->surface))
		blog(LOG_ERROR, "Cannot swap EGL buffers: %s", get_egl_error_string());

	eglMakeCurrent(presenter->display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
}

static void *gl_x11_egl_presenter_thread(void *data)
{
	struct gl_presenter *presenter = data;

	os_set_thread_name("libobs-opengl: present");
	/* The bound API is per thread. */
	eglBindAPI(EGL_OPENGL_API);

	pthread_mutex_lock(&presenter->mutex);
	while (!presenter->stop) {
		if (!presenter->busy) {
			pthread_cond_wait(&presenter->cond, &presenter->mutex);
			continue;
		}

		pthread_mutex_unlock(&presenter->mutex);
		gl_x11_egl_presenter_swap(presenter);
		pthread_mutex_lock(&presenter->mutex);

		presenter->busy = false;
		pthread_cond_broadcast(&presenter->cond);
	}
	pthread_mutex_unlock(&presenter->mutex);

	eglReleaseThread();
	return NULL;
}

static struct gl_presenter *gl_x11_egl_presenter_create(const struct gl_platform *plat, EGLSurface surface)
{
	struct gl_presenter *presenter = bzalloc(sizeof(struct gl_presenter));
	presenter->display = plat->edisplay;
	presenter->surface = surface;

	eglBindAPI(EGL_OPENGL_API);
	presenter->context = eglCreateContext(plat->edisplay, plat->config, plat->context, ctx_attribs);
	if (presenter->context == EGL_NO_CONTEXT) {
		blog(LOG_WARNING, "Cannot create a present context: %s", get_egl_error_string());
		goto fail_context;
	}

	if (pthread_mutex_init(&presenter->mutex, NULL) != 0)
		goto fail_mutex;
	if (pthread_cond_init(&presenter->cond, NULL) != 0)
		goto fail_cond;
	if (pthread_create(&presenter->thread, NULL, gl_x11_egl_presenter_thread, presenter) != 0)
		goto fail_thread;

	return presenter;

fail_thread:
	pthread_cond_destroy(&presenter->cond);
fail_cond:
	pthread_mutex_destroy(&presenter->mutex);
fail_mutex:
	eglDestroyContext(presenter->display, presenter->context);
fail_context:
	bfree(presenter);
	return NULL;
}

static bool gl_x11_egl_presenter_busy(struct gl_presenter *presenter)
{
	if (!presenter)
		return false;

	pthread_mutex_lock(&presenter->mutex);
	const bool busy = presenter->busy;
	pthread_mutex_unlock(&presenter->mutex);
	return busy;
}

static void gl_x11_egl_presenter_wait(struct gl_presenter *presenter)
{
	pthread_mutex_lock(&presenter->mutex);
	while (presenter->busy)
		pthread_cond_wait(&presenter->cond, &presenter->mutex);
	pthread_mutex_unlock(&presenter->mutex);
}

/* Waits for a swap in progress. The graphics context is current. */
static void gl_x11_egl_presenter_destroy(struct gl_presenter *presenter)
{
	if (!presenter)
		return;

	gl_x11_egl_presenter_wait(presenter);

	pthread_mutex_lock(&presenter->mutex);
	presenter->stop = true;
	pthread_cond_broadcast(&presenter->cond);
	pthread_mutex_unlock(&presenter->mutex);
	pthread_join(presenter->thread, NULL);

	if (presenter->drawn)
		glDeleteSync(presenter->drawn);
	eglDestroyContext(presenter->display, presenter->context);
	pthread_cond_destroy(&presenter->cond);
	pthread_mutex_destroy(&presenter->mutex);
	bfree(presenter);
}

static bool gl_x11_egl_make_current(struct gl_platform *plat, EGLSurface surface)
{
	if (!eglMakeCurrent(plat->edisplay, surface, surface, plat->context)) {
		blog(LOG_ERROR, "Failed to make context current: %s", get_egl_error_string());
		return false;
	}

	plat->draw_surface = surface;
	return true;
}

static EGLDisplay get_egl_display(struct gl_platform *plat)
{
	Display *display = plat->xdisplay;
	EGLDisplay edisplay = EGL_NO_DISPLAY;
	const char *egl_client_extensions = NULL;

	egl_client_extensions = eglQueryString(EGL_NO_DISPLAY, EGL_EXTENSIONS);

	PFNEGLGETPLATFORMDISPLAYEXTPROC get_platform_display_ext =
		(PFNEGLGETPLATFORMDISPLAYEXTPROC)(strstr(egl_client_extensions, "EGL_EXT_platform_base")
							  ? eglGetProcAddress("eglGetPlatformDisplayEXT")
							  : NULL);

	if (get_platform_display_ext) {
		const EGLint plat_attribs[] = {EGL_NONE};
		edisplay = get_platform_display_ext(EGL_PLATFORM_X11_EXT, display, plat_attribs);
		if (EGL_NO_DISPLAY == edisplay)
			blog(LOG_ERROR, "Failed to get EGL/X11 display");
	}

	if (EGL_NO_DISPLAY == edisplay)
		edisplay = eglGetDisplay(display);

	return edisplay;
}

static bool gl_context_create(struct gl_platform *plat)
{
	Display *display = plat->xdisplay;
	int frame_buf_config_count = 0;
	EGLDisplay edisplay = EGL_NO_DISPLAY;
	EGLConfig config = NULL;
	EGLContext context = EGL_NO_CONTEXT;
	int egl_min = 0, egl_maj = 0;
	bool success = false;

	eglBindAPI(EGL_OPENGL_API);

	edisplay = get_egl_display(plat);

	if (EGL_NO_DISPLAY == edisplay) {
		blog(LOG_ERROR, "Failed to get EGL display using eglGetDisplay");
		return false;
	}

	if (!eglInitialize(edisplay, &egl_maj, &egl_min)) {
		blog(LOG_ERROR, "Failed to initialize EGL: %s", get_egl_error_string());
		return false;
	}

	if (!eglChooseConfig(edisplay, ctx_config_attribs, &config, 1, &frame_buf_config_count)) {
		blog(LOG_ERROR, "Unable to find suitable EGL config: %s", get_egl_error_string());
		goto error;
	}

	context = eglCreateContext(edisplay, config, EGL_NO_CONTEXT, ctx_attribs);
#ifdef _DEBUG
	if (EGL_NO_CONTEXT == context) {
		const EGLint error = eglGetError();
		if (error == EGL_BAD_ATTRIBUTE) {
			/* Sometimes creation fails because debug gl is not supported */
			blog(LOG_ERROR, "Unable to create EGL context with DEBUG attrib, trying without");
			context = eglCreateContext(edisplay, config, EGL_NO_CONTEXT, ctx_attribs + 2);
		} else {
			blog(LOG_ERROR, "Unable to create EGL context: %s", get_egl_error_string2(error));
			goto error;
		}
	}
#endif
	if (EGL_NO_CONTEXT == context) {
		blog(LOG_ERROR, "Unable to create EGL context: %s", get_egl_error_string());
		goto error;
	}

	plat->pbuffer = eglCreatePbufferSurface(edisplay, config, ctx_pbuffer_attribs);
	if (EGL_NO_SURFACE == plat->pbuffer) {
		blog(LOG_ERROR, "Failed to create OpenGL pbuffer: %s", get_egl_error_string());
		goto error;
	}

	plat->edisplay = edisplay;
	plat->config = config;
	plat->context = context;

	success = true;
	blog(LOG_DEBUG, "Created EGLDisplay %p", plat->edisplay);

error:
	if (!success) {
		if (EGL_NO_CONTEXT != context)
			eglDestroyContext(edisplay, context);
		eglTerminate(edisplay);
	}

	XSync(display, false);
	return success;
}

static void gl_context_destroy(struct gl_platform *plat)
{
	eglMakeCurrent(plat->edisplay, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
	eglDestroyContext(plat->edisplay, plat->context);
}

static struct gl_windowinfo *gl_x11_egl_windowinfo_create(const struct gs_init_data *info)
{
	UNUSED_PARAMETER(info);
	/* Zeroed: a swap chain that fails to init is still cleaned up. */
	return bzalloc(sizeof(struct gl_windowinfo));
}

static void gl_x11_egl_windowinfo_destroy(struct gl_windowinfo *info)
{
	bfree(info);
}

static Display *open_windowless_display(bool *should_close)
{
	Display *platform_display = obs_get_nix_platform_display();
	Display *display;
	xcb_connection_t *xcb_conn;

	if (platform_display) {
		display = platform_display;
		*should_close = false;
	} else {
		display = XOpenDisplay(NULL);
		*should_close = true;
	}

	if (!display) {
		blog(LOG_ERROR, "Unable to open new X connection!");
		return NULL;
	}

	xcb_conn = XGetXCBConnection(display);
	if (!xcb_conn) {
		blog(LOG_ERROR, "Unable to get XCB connection to main display");
		goto error;
	}

	if (!gladLoadEGL()) {
		blog(LOG_ERROR, "Unable to load EGL entry functions.");
		goto error;
	}

	return display;

error:
	if (*should_close)
		XCloseDisplay(display);
	return NULL;
}

static int x_error_handler(Display *display, XErrorEvent *error)
{
	char str1[512];
	char str2[512];
	char str3[512];
	XGetErrorText(display, error->error_code, str1, sizeof(str1));
	XGetErrorText(display, error->request_code, str2, sizeof(str2));
	XGetErrorText(display, error->minor_code, str3, sizeof(str3));

	blog(LOG_ERROR,
	     "X Error: %s, Major opcode: %s, "
	     "Minor opcode: %s, Serial: %lu",
	     str1, str2, str3, error->serial);
	return 0;
}

static struct gl_platform *gl_x11_egl_platform_create(gs_device_t *device, uint32_t adapter)
{
	/* There's some trickery here... we're mixing libX11, xcb, and EGL
	   For an explanation see here: http://xcb.freedesktop.org/MixingCalls/
	   Essentially, EGL requires Xlib. Everything else we use xcb. */
	struct gl_platform *plat = bmalloc(sizeof(struct gl_platform));
	Display *display = open_windowless_display(&plat->close_xdisplay);

	if (!display) {
		goto fail_display_open;
	}

	XSetEventQueueOwner(display, XCBOwnsEventQueue);
	XSetErrorHandler(x_error_handler);

	/* We assume later that cur_swap is already set. */
	device->plat = plat;

	plat->xdisplay = display;
	plat->geometry_generation = 0;

	if (!gl_context_create(plat)) {
		blog(LOG_ERROR, "Failed to create context!");
		goto fail_context_create;
	}

	if (!eglMakeCurrent(plat->edisplay, plat->pbuffer, plat->pbuffer, plat->context)) {
		blog(LOG_ERROR, "Failed to make context current: %s", get_egl_error_string());
		goto fail_make_current;
	}

	if (!gladLoadGL()) {
		blog(LOG_ERROR, "Failed to load OpenGL entry functions.");
		goto fail_load_gl;
	}

	plat->drm_fd = get_drm_render_node_fd(plat->edisplay);
	if (plat->drm_fd < 0) {
		blog(LOG_WARNING, "Unable to open DRM render node.");
	}

	goto success;

fail_load_gl:
fail_make_current:
	gl_context_destroy(plat);
fail_context_create:
	if (plat->close_xdisplay)
		XCloseDisplay(plat->xdisplay);
fail_display_open:
	bfree(plat);
	plat = NULL;
success:
	UNUSED_PARAMETER(adapter);
	return plat;
}

static void gl_x11_egl_platform_destroy(struct gl_platform *plat)
{
	if (!plat)
		return;

	gl_context_destroy(plat);
	eglTerminate(plat->edisplay);
	if (plat->close_xdisplay)
		XCloseDisplay(plat->xdisplay);
	close_drm_render_node_fd(plat->drm_fd);
	bfree(plat);
}

static bool gl_x11_egl_platform_init_swapchain(struct gs_swap_chain *swap)
{
	const struct gl_platform *plat = swap->device->plat;
	Display *display = plat->xdisplay;
	xcb_connection_t *xcb_conn = XGetXCBConnection(display);
	xcb_window_t wid = xcb_generate_id(xcb_conn);
	xcb_window_t parent = swap->info.window.id;
	xcb_get_geometry_reply_t *geometry = get_window_geometry(xcb_conn, parent);
	bool status = false;

	int visual;

	if (!geometry)
		goto fail_geometry_request;

	{
		if (!eglGetConfigAttrib(plat->edisplay, plat->config, EGL_NATIVE_VISUAL_ID, (EGLint *)&visual)) {
			blog(LOG_ERROR, "Cannot get visual id for EGL context: %s", get_egl_error_string());
			goto fail_visual_id;
		}
	}

	xcb_colormap_t colormap = xcb_generate_id(xcb_conn);
	uint32_t mask = XCB_CW_BORDER_PIXEL | XCB_CW_EVENT_MASK | XCB_CW_COLORMAP;
	uint32_t mask_values[] = {0, XCB_EVENT_MASK_STRUCTURE_NOTIFY, colormap};

	/* From here on a failure leaves what was made to
	 * gl_x11_egl_platform_cleanup_swapchain(). */
	xcb_create_colormap(xcb_conn, XCB_COLORMAP_ALLOC_NONE, colormap, parent, (xcb_visualid_t)visual);
	swap->wi->colormap = colormap;

	xcb_void_cookie_t window_cookie = xcb_create_window_checked(xcb_conn, 24 /* Hardcoded? */, wid, parent, 0, 0,
								    geometry->width, geometry->height, 0, 0,
								    (xcb_visualid_t)visual, mask, mask_values);
	xcb_generic_error_t *err = xcb_request_check(xcb_conn, window_cookie);
	if (err != NULL) {
		char text[512];
		XGetErrorText(display, err->error_code, text, sizeof(text));
		blog(LOG_ERROR,
		     "Swapchain window creation failed: %s"
		     ", Major opcode: %d, Minor opcode: %d",
		     text, err->major_code, err->minor_code);
		free(err);
		goto fail_window_surface;
	}
	swap->wi->window = wid;

	const EGLSurface surface = eglCreateWindowSurface(plat->edisplay, plat->config, wid, 0);
	if (EGL_NO_SURFACE == surface) {
		blog(LOG_ERROR, "Cannot get window EGL surface: %s", get_egl_error_string());
		goto fail_window_surface;
	}

	swap->wi->surface = surface;
	swap->wi->interval_set = false;
	swap->wi->width = geometry->width;
	swap->wi->height = geometry->height;
	swap->wi->geometry_generation = plat->geometry_generation;

	xcb_map_window(xcb_conn, wid);

	status = true;
	goto success;

fail_window_surface:
fail_visual_id:
fail_geometry_request:
success:
	free(geometry);
	return status;
}

static void gl_x11_egl_platform_cleanup_swapchain(struct gs_swap_chain *swap)
{
	const struct gl_platform *plat = swap->device->plat;
	struct gl_windowinfo *wi = swap->wi;
	if (!wi)
		return;

	/* Waits for a swap in progress, which still uses the surface and the window. */
	gl_x11_egl_presenter_destroy(wi->presenter);
	wi->presenter = NULL;

	xcb_connection_t *xcb_conn = XGetXCBConnection(plat->xdisplay);

	/* gs_swapchain_destroy() has made another surface current. */
	if (wi->surface != EGL_NO_SURFACE && !eglDestroySurface(plat->edisplay, wi->surface))
		blog(LOG_ERROR, "Cannot destroy window EGL surface: %s", get_egl_error_string());

	/* The window is already gone if its parent is: that error is dropped. */
	if (wi->window)
		xcb_discard_reply(xcb_conn, xcb_destroy_window_checked(xcb_conn, wi->window).sequence);
	if (wi->colormap)
		xcb_discard_reply(xcb_conn, xcb_free_colormap_checked(xcb_conn, wi->colormap).sequence);
	xcb_flush(xcb_conn);
}

static void gl_x11_egl_device_enter_context(gs_device_t *device)
{
	struct gl_platform *plat = device->plat;
	struct gl_windowinfo *wi = device->cur_swap ? device->cur_swap->wi : NULL;

	/* A surface being presented belongs to its present thread. */
	if (wi && gl_x11_egl_presenter_busy(wi->presenter))
		wi = NULL;

	if (!gl_x11_egl_make_current(plat, wi ? wi->surface : plat->pbuffer))
		return;

	/* EGL sets the interval on the current draw surface. */
	if (wi && !wi->interval_set) {
		if (eglSwapInterval(plat->edisplay, 0) == EGL_FALSE)
			blog(LOG_ERROR, "eglSwapInterval failed");
		else
			wi->interval_set = true;
	}
}

static void gl_x11_egl_device_leave_context(gs_device_t *device)
{
	const EGLDisplay display = device->plat->edisplay;

	if (!eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT)) {
		blog(LOG_ERROR, "Failed to reset current context: %s", get_egl_error_string());
	}
	device->plat->draw_surface = EGL_NO_SURFACE;
}

static void *gl_x11_egl_device_get_device_obj(gs_device_t *device)
{
	return device->plat->context;
}

static void gl_x11_egl_getclientsize(const struct gs_swap_chain *swap, uint32_t *width, uint32_t *height)
{
	struct gl_windowinfo *wi = swap->wi;
	struct gl_platform *plat = swap->device->plat;
	if (wi->geometry_generation != plat->geometry_generation) {
		xcb_get_geometry_reply_t *geometry = get_window_geometry(XGetXCBConnection(plat->xdisplay), wi->window);
		if (geometry) {
			wi->width = geometry->width;
			wi->height = geometry->height;
			wi->geometry_generation = plat->geometry_generation;
			free(geometry);
		}
	}
	*width = wi->width;
	*height = wi->height;
}

static void gl_x11_egl_update(gs_device_t *device)
{
	Display *display = device->plat->xdisplay;
	xcb_window_t window = device->cur_swap->wi->window;

	uint32_t values[] = {device->cur_swap->info.cx, device->cur_swap->info.cy};

	xcb_configure_window(XGetXCBConnection(display), window, XCB_CONFIG_WINDOW_WIDTH | XCB_CONFIG_WINDOW_HEIGHT,
			     values);
	/* Read back the actual child size once on the next use. A configure
	 * request can fail or be redirected, and its event may arrive later. */
	device->cur_swap->wi->geometry_generation = device->plat->geometry_generation - 1u;
}

static void gl_x11_egl_clear_context(gs_device_t *device)
{
	Display *display = device->plat->edisplay;

	if (!eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT)) {
		blog(LOG_ERROR, "Failed to reset current context.");
	}
	device->plat->draw_surface = EGL_NO_SURFACE;
}

static void gl_x11_egl_device_load_swapchain(gs_device_t *device, gs_swapchain_t *swap)
{
	if (device->cur_swap == swap)
		return;

	device->cur_swap = swap;

	device_enter_context(device);
}

static void gl_x11_egl_device_present(gs_device_t *device)
{
	Display *display = device->plat->xdisplay;

	xcb_connection_t *xcb_conn = XGetXCBConnection(display);
	xcb_generic_event_t *xcb_event;
	while ((xcb_event = xcb_poll_for_event(xcb_conn))) {
		/* The queue is shared by all swapchains. Recheck each lazily after
		 * a configure, including windows that are not currently bound. */
		if ((xcb_event->response_type & 0x7f) == XCB_CONFIGURE_NOTIFY)
			device->plat->geometry_generation++;
		free(xcb_event);
	}

	struct gl_platform *plat = device->plat;
	struct gl_windowinfo *wi = device->cur_swap->wi;

	if (wi->asks_ready && !wi->presenter && !wi->presents_inline) {
		wi->presenter = gl_x11_egl_presenter_create(plat, wi->surface);
		wi->presents_inline = !wi->presenter;
	}

	struct gl_presenter *presenter = wi->presenter;
	if (!presenter) {
		if (!eglSwapBuffers(plat->edisplay, wi->surface))
			blog(LOG_ERROR, "Cannot swap EGL buffers: %s", get_egl_error_string());
		return;
	}

	/* Only a caller that drew without asking can find a swap in progress. */
	gl_x11_egl_presenter_wait(presenter);

	/* Let the surface go, so that the present thread can take it. If it
	 * stays here, present it here: the next frame hands over again. */
	if (!gl_x11_egl_make_current(plat, plat->pbuffer)) {
		if (!eglSwapBuffers(plat->edisplay, wi->surface))
			blog(LOG_ERROR, "Cannot swap EGL buffers: %s", get_egl_error_string());
		return;
	}

	if (presenter->drawn)
		glDeleteSync(presenter->drawn);
	presenter->drawn = glFenceSync(GL_SYNC_GPU_COMMANDS_COMPLETE, 0);
	glFlush();

	pthread_mutex_lock(&presenter->mutex);
	presenter->busy = true;
	pthread_cond_broadcast(&presenter->cond);
	pthread_mutex_unlock(&presenter->mutex);
}

static bool gl_x11_egl_device_is_present_ready(gs_device_t *device)
{
	if (!device->cur_swap)
		return true;

	struct gl_windowinfo *wi = device->cur_swap->wi;
	wi->asks_ready = true;

	if (gl_x11_egl_presenter_busy(wi->presenter))
		return false;

	/* The swap chain was loaded before, or its present just returned. */
	if (device->plat->draw_surface != wi->surface)
		device_enter_context(device);
	return device->plat->draw_surface == wi->surface;
}

static struct gs_texture *gl_x11_egl_device_texture_create_from_dmabuf(gs_device_t *device, unsigned int width,
								       unsigned int height, uint32_t drm_format,
								       enum gs_color_format color_format,
								       uint32_t n_planes, const int *fds,
								       const uint32_t *strides, const uint32_t *offsets,
								       const uint64_t *modifiers)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_create_dmabuf_image(plat->edisplay, width, height, drm_format, color_format, n_planes, fds,
					  strides, offsets, modifiers);
}

static struct gs_texture *gl_x11_egl_device_texture_create_from_pixmap(gs_device_t *device, uint32_t width,
								       uint32_t height,
								       enum gs_color_format color_format,
								       uint32_t target, void *pixmap)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_create_texture_from_pixmap(plat->edisplay, width, height, color_format, (EGLint)target,
						 (EGLClientBuffer)pixmap);
}

static bool gl_x11_egl_device_query_dmabuf_capabilities(gs_device_t *device, enum gs_dmabuf_flags *dmabuf_flags,
							uint32_t **drm_formats, size_t *n_formats)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_query_dmabuf_capabilities(plat->edisplay, dmabuf_flags, drm_formats, n_formats);
}

static bool gl_x11_egl_device_query_dmabuf_modifiers_for_format(gs_device_t *device, uint32_t drm_format,
								uint64_t **modifiers, size_t *n_modifiers)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_query_dmabuf_modifiers_for_format(plat->edisplay, drm_format, modifiers, n_modifiers);
}

static bool gl_x11_egl_enum_adapters(gs_device_t *device, bool (*callback)(void *param, const char *name, uint32_t id),
				     void *param)
{
	return gl_egl_enum_adapters(device->plat->edisplay, callback, param);
}

static bool gl_x11_egl_device_query_sync_capabilities(gs_device_t *device)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_query_sync_capabilities(plat->drm_fd);
}

static gs_sync_t *gl_x11_egl_device_sync_create(gs_device_t *device)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_create_sync(plat->edisplay);
}

static gs_sync_t *gl_x11_egl_device_sync_create_from_syncobj_timeline_point(gs_device_t *device, int syncobj_fd,
									    uint64_t timeline_point)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_create_sync_from_syncobj_timeline_point(plat->edisplay, plat->drm_fd, syncobj_fd, timeline_point);
}

static void gl_x11_egl_device_sync_destroy(gs_device_t *device, gs_sync_t *sync)
{
	struct gl_platform *plat = device->plat;

	gl_egl_device_sync_destroy(plat->edisplay, sync);
}

static bool gl_x11_egl_device_sync_export_syncobj_timeline_point(gs_device_t *device, gs_sync_t *sync, int syncobj_fd,
								 uint64_t timeline_point)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_sync_export_syncobj_timeline_point(plat->edisplay, sync, plat->drm_fd, syncobj_fd,
							 timeline_point);
}

static bool gl_x11_egl_device_sync_signal_syncobj_timeline_point(gs_device_t *device, int syncobj_fd,
								 uint64_t timeline_point)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_sync_signal_syncobj_timeline_point(plat->drm_fd, syncobj_fd, timeline_point);
}

static bool gl_x11_egl_device_sync_wait(gs_device_t *device, gs_sync_t *sync)
{
	struct gl_platform *plat = device->plat;

	return gl_egl_sync_wait(plat->edisplay, sync);
}

static const struct gl_winsys_vtable egl_x11_winsys_vtable = {
	.windowinfo_create = gl_x11_egl_windowinfo_create,
	.windowinfo_destroy = gl_x11_egl_windowinfo_destroy,
	.platform_create = gl_x11_egl_platform_create,
	.platform_destroy = gl_x11_egl_platform_destroy,
	.platform_init_swapchain = gl_x11_egl_platform_init_swapchain,
	.platform_cleanup_swapchain = gl_x11_egl_platform_cleanup_swapchain,
	.device_enter_context = gl_x11_egl_device_enter_context,
	.device_leave_context = gl_x11_egl_device_leave_context,
	.device_get_device_obj = gl_x11_egl_device_get_device_obj,
	.getclientsize = gl_x11_egl_getclientsize,
	.clear_context = gl_x11_egl_clear_context,
	.update = gl_x11_egl_update,
	.device_load_swapchain = gl_x11_egl_device_load_swapchain,
	.device_present = gl_x11_egl_device_present,
	.device_is_present_ready = gl_x11_egl_device_is_present_ready,
	.device_texture_create_from_dmabuf = gl_x11_egl_device_texture_create_from_dmabuf,
	.device_query_dmabuf_capabilities = gl_x11_egl_device_query_dmabuf_capabilities,
	.device_query_dmabuf_modifiers_for_format = gl_x11_egl_device_query_dmabuf_modifiers_for_format,
	.device_texture_create_from_pixmap = gl_x11_egl_device_texture_create_from_pixmap,
	.device_enum_adapters = gl_x11_egl_enum_adapters,
	.device_query_sync_capabilities = gl_x11_egl_device_query_sync_capabilities,
	.device_sync_create = gl_x11_egl_device_sync_create,
	.device_sync_create_from_syncobj_timeline_point = gl_x11_egl_device_sync_create_from_syncobj_timeline_point,
	.device_sync_destroy = gl_x11_egl_device_sync_destroy,
	.device_sync_export_syncobj_timeline_point = gl_x11_egl_device_sync_export_syncobj_timeline_point,
	.device_sync_signal_syncobj_timeline_point = gl_x11_egl_device_sync_signal_syncobj_timeline_point,
	.device_sync_wait = gl_x11_egl_device_sync_wait,
};

const struct gl_winsys_vtable *gl_x11_egl_get_winsys_vtable(void)
{
	return &egl_x11_winsys_vtable;
}
