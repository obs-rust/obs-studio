#pragma once

#include <string>

/*
 * The ICE server a WHIP server offers in one Link header, before it becomes
 * an rtc::IceServer:
 * <turn:turn.example.net>; username="user"; credential="myPassword";
 *
 * https://www.ietf.org/archive/id/draft-ietf-wish-whip-13.html#section-4.4
 */
struct whip_link_ice_server {
	std::string url;
	std::string username;
	std::string password;
};

/* Consumes val the way WHIPOutput::ParseLinkHeader always has: on return it
 * holds only the header's last token, which the caller logs on failure (never
 * the credential, unless it comes last). */
static inline whip_link_ice_server whip_parse_link_header(std::string &val)
{
	whip_link_ice_server server;

	auto extractUrl = [](std::string input) -> std::string {
		auto head = input.find("<") + 1;
		auto tail = input.find(">");

		if (head == std::string::npos || tail == std::string::npos) {
			return "";
		}
		return input.substr(head, tail - head);
	};

	auto extractValue = [](std::string input) -> std::string {
		auto head = input.find("\"") + 1;
		auto tail = input.find_last_of("\"");

		if (head == std::string::npos || tail == std::string::npos) {
			return "";
		}
		return input.substr(head, tail - head);
	};

	while (true) {
		std::string token = val;
		auto pos = token.find(";");
		if (pos != std::string::npos) {
			token = val.substr(0, pos);
		}

		/* turns: is TURN over TLS (RFC 7065), which libdatachannel
		 * supports. */
		if ((token.find("<stun:", 0) == 0) || (token.find("<turn:", 0) == 0) ||
		    (token.find("<turns:", 0) == 0)) {
			server.url = extractUrl(token);
		} else if (token.find("username=") != std::string::npos) {
			server.username = extractValue(token);
		} else if (token.find("credential=") != std::string::npos) {
			server.password = extractValue(token);
		}

		if (pos == std::string::npos) {
			break;
		}
		val.erase(0, pos + 1);
	}

	return server;
}
