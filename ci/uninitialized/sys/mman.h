/* See ../uuid/uuid.h. */
#pragma once

#include_next <sys/mman.h>

#ifndef MFD_CLOEXEC
#define MFD_CLOEXEC 0x0001U
int memfd_create(const char *name, unsigned int flags);
#endif
