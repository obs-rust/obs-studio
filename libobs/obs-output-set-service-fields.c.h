#include "libobs/build/libobs.pch.h"

/* The output and service steps of obs_output_set_service() (#6210). The
 * Rust core runs them in the original's order; C keeps the NULL check and
 * its diagnostic, the flag check and its warning and every field, so no
 * layout is mirrored. The C reference's original
 * (libobs.ported-output-set-service) reaches the unity-local helpers of
 * obs-output.c.h through the flag and active entries. */

/* Unity-local helpers remain in obs-output.c.h, later in this group. */
static inline bool active(const struct obs_output *output);
static inline bool log_flag_service(const struct obs_output *output, const char *func_name);

bool obs_output_set_service_valid(const obs_output_t *output, const char *func);
bool obs_output_set_service_flag(const obs_output_t *output, const char *func);
bool obs_output_set_service_active(const obs_output_t *output);
bool obs_output_set_service_service_active(const obs_service_t *service);
obs_output_t *obs_output_set_service_former(const obs_service_t *service);
void obs_output_set_service_detach(obs_output_t *former);
void obs_output_set_service_store(obs_output_t *output, obs_service_t *service);
void obs_output_set_service_link(obs_service_t *service, obs_output_t *output);

/* obs_output_valid() names its argument: the parameter stays `output`. */
bool obs_output_set_service_valid(const obs_output_t *output, const char *func)
{
	return obs_output_valid(output, func);
}

bool obs_output_set_service_flag(const obs_output_t *output, const char *func)
{
	return log_flag_service(output, func);
}

bool obs_output_set_service_active(const obs_output_t *output)
{
	return active(output);
}

bool obs_output_set_service_service_active(const obs_service_t *service)
{
	return service->active;
}

obs_output_t *obs_output_set_service_former(const obs_service_t *service)
{
	return service->output;
}

void obs_output_set_service_detach(obs_output_t *former)
{
	former->service = NULL;
}

void obs_output_set_service_store(obs_output_t *output, obs_service_t *service)
{
	output->service = service;
}

void obs_output_set_service_link(obs_service_t *service, obs_output_t *output)
{
	service->output = output;
}
