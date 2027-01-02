/* Closing OBS during a download (obs-rust/obs-studio#8381, #7817).
 *
 * OBSBasic::closeWindow() waits for the update thread, which can be in the
 * middle of a download of more than 200 MB, or at a server that says nothing.
 * The window then did not answer until the download ended.
 *
 * The real GetRemoteFile() against a local server that never finishes. */
#include "frontend/utility/RemoteTextThread.cpp.hpp"

#include <QCoreApplication>

#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>

#include <cstdio>
#include <cstdlib>

namespace {
OBSApp app;
}

OBSApp *App()
{
	return &app;
}

static void check(bool ok, const char *what)
{
	if (!ok) {
		std::fprintf(stderr, "FAILED: %s\n", what);
		/* A thread that does not end cannot be joined: end here. */
		std::_Exit(1);
	}
}

class Download : public QThread {
public:
	std::string url;
	std::string body;
	std::string error;
	bool ok = true;

	void run() override { ok = GetRemoteFile(url.c_str(), body, error); }
};

int main(int argc, char **argv)
{
	QCoreApplication core(argc, argv);

	const int server = socket(AF_INET, SOCK_STREAM, 0);
	sockaddr_in address = {};
	address.sin_family = AF_INET;
	address.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
	socklen_t length = sizeof(address);
	check(server >= 0 && bind(server, reinterpret_cast<sockaddr *>(&address), length) == 0 &&
		      listen(server, 1) == 0 &&
		      getsockname(server, reinterpret_cast<sockaddr *>(&address), &length) == 0,
	      "a local server listens");

	Download download;
	download.url = "http://127.0.0.1:" + std::to_string(ntohs(address.sin_port)) + "/update.zip";
	download.start();

	const int client = accept(server, nullptr, nullptr);
	check(client >= 0, "the download connects");
	const std::string start = "HTTP/1.1 200 OK\r\nContent-Length: 220000000\r\n\r\nPK";
	check(write(client, start.data(), start.size()) == static_cast<ssize_t>(start.size()), "the server answers");

	/* What closeWindow() does, with an end. */
	download.requestInterruption();
	check(download.wait(10000), "closing ends a download that is not finished");
	check(!download.ok, "a download that closing ended has failed");

	close(client);
	close(server);
	std::puts("ok");
	return 0;
}
