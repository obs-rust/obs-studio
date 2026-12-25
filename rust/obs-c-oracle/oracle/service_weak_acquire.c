/* Original acquisition bodies with private names, over the real C layout. */
#define obs_weak_service_weak_get_ref oracle_obs_weak_service_weak_get_ref
#define obs_weak_service_target oracle_obs_weak_service_target
#include "obs-service-weak-acquire.c.h"
#undef obs_weak_service_target
#undef obs_weak_service_weak_get_ref
