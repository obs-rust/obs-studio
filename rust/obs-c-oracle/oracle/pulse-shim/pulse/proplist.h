/* Test-only stand-in for libpulse's <pulse/proplist.h>, for the
 * pulseaudio-wrapper oracle (oracle/pulse_wrapper.c) and its adapter. As
 * <pulse/thread-mainloop.h> next to it: libpulse's own header where
 * installed, else the property names and the four calls the wrapper makes. */

#pragma once

#if defined(__GNUC__)
/* #include_next is a GNU extension; -Wpedantic would flag it here. */
#pragma GCC system_header
#endif

#if defined(__has_include_next)
#if __has_include_next(<pulse/proplist.h>)
#include_next <pulse/proplist.h>
#define OBS_ORACLE_PULSE_PROPLIST_REAL 1
#endif
#endif

#ifndef OBS_ORACLE_PULSE_PROPLIST_REAL
typedef struct pa_proplist pa_proplist;

#define PA_PROP_APPLICATION_NAME "application.name"
#define PA_PROP_APPLICATION_ICON_NAME "application.icon-name"
#define PA_PROP_MEDIA_ROLE "media.role"

pa_proplist *pa_proplist_new(void);
void pa_proplist_free(pa_proplist *p);
int pa_proplist_sets(pa_proplist *p, const char *key, const char *value);
#endif
