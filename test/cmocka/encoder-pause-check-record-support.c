/* test_encoder_pause_check_rust: the real private adapters of the pause checks
 * and of the pause record they lock (#7706), compiled with the unchanged
 * characterization's own definitions
 * (pthread_mutex_lock=pause_check_record_lock and the unlock), so they lock
 * and unlock through the test's recorders exactly as the C target binds the
 * original. */
#include "libobs/obs-encoder-pause-check-fields.c.h"
#include "libobs/obs-pause-record-fields.c.h"
