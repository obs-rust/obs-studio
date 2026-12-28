/* The part of <sndio.h> that plugins/sndio uses, for tests that run the sndio
 * source without a sndio server or libsndio. The test defines every function
 * declared here. The struct and macros match sndio 1.10. */

#pragma once

#include <stddef.h>
#include <sys/types.h>

#define SIO_DEVANY "default"

struct sio_hdl;
struct pollfd;

struct sio_par {
	unsigned int bits;
	unsigned int bps;
	unsigned int sig;
	unsigned int le;
	unsigned int msb;
	unsigned int rchan;
	unsigned int pchan;
	unsigned int rate;
	unsigned int bufsz;
#define SIO_IGNORE 0
#define SIO_SYNC 1
#define SIO_ERROR 2
	unsigned int xrun;
	unsigned int round;
	unsigned int appbufsz;
	int __pad[3];
	unsigned int __magic;
};

#define SIO_PLAY 1
#define SIO_REC 2

#define SIO_BPS(bits) (((bits) <= 8) ? 1 : (((bits) <= 16) ? 2 : 4))

void sio_initpar(struct sio_par *);
struct sio_hdl *sio_open(const char *, unsigned int, int);
void sio_close(struct sio_hdl *);
int sio_setpar(struct sio_hdl *, struct sio_par *);
size_t sio_read(struct sio_hdl *, void *, size_t);
int sio_start(struct sio_hdl *);
int sio_stop(struct sio_hdl *);
int sio_nfds(struct sio_hdl *);
int sio_pollfd(struct sio_hdl *, struct pollfd *, int);
int sio_revents(struct sio_hdl *, struct pollfd *);
int sio_eof(struct sio_hdl *);
