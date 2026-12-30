/* For a fixture that compiles pulseaudio-wrapper.c.h over its own fake
 * libpulse and links no libpulse: the wrapper cancels a request whose caller
 * gives it up (obs-rust/obs-studio#7981). The fake's operations are answered
 * at once, so nothing reaches this. */
#include <pulse/operation.h>

void pa_operation_cancel(pa_operation *o)
{
	(void)o;
}
