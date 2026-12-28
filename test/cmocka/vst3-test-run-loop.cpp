// SPDX-License-Identifier: MIT
// Drives one Linux VST3 run loop through a real Qt event loop (#5538).
// CMake builds this file twice: with OBS_VST3_RUST_HOST it runs the shipped
// Rust run loop, without it the original C++ RunLoopImpl. Every check compares
// against the C++ behavior, and vst3-test-run-loop.cmake compares the two
// transcripts.

#include "plugins/obs-vst3/build/obs-vst3.linux.pch.hpp"
#include "plugins/obs-vst3/QtRunLoop.cpp.hpp"
#include "plugins/obs-vst3/RunLoopImpl.cpp.hpp"

#include <QCoreApplication>
#include <QDeadlineTimer>
#include <QEventLoop>

#include <array>
#include <cerrno>
#include <cstdio>
#include <functional>

#include <fcntl.h>
#include <unistd.h>

using namespace Steinberg;

namespace {
int failures = 0;

void check(const char *name, long actual, long expected)
{
	std::printf("VST3_RUN_LOOP %s=%ld\n", name, actual);
	if (actual != expected) {
		std::fprintf(stderr, "%s: expected %ld, got %ld\n", name, expected, actual);
		++failures;
	}
}

class Loop {
public:
	Linux::IRunLoop *operator->() const
	{
#ifdef OBS_VST3_RUST_HOST
		return impl->interface();
#else
		return impl.get();
#endif
	}

	void destroy() { impl.reset(); }

private:
#ifdef OBS_VST3_RUST_HOST
	std::unique_ptr<QtRunLoop> impl = std::make_unique<QtRunLoop>();
#else
	std::unique_ptr<RunLoopImpl> impl = std::make_unique<RunLoopImpl>();
#endif
};

class Pipe {
public:
	Pipe()
	{
		if (pipe2(ends.data(), O_CLOEXEC | O_NONBLOCK) != 0) {
			std::perror("pipe2");
			std::exit(2);
		}
	}
	~Pipe()
	{
		close(ends[0]);
		close(ends[1]);
	}
	Pipe(const Pipe &) = delete;
	Pipe &operator=(const Pipe &) = delete;

	int fd() const { return ends[0]; }
	void signal() const
	{
		if (write(ends[1], "x", 1) != 1) {
			std::perror("write");
			std::exit(2);
		}
	}
	// A handler called once too often finds the pipe empty. The checks report that.
	static void consume(int fd)
	{
		char byte;
		if (read(fd, &byte, 1) != 1 && errno != EAGAIN) {
			std::perror("read");
			std::exit(2);
		}
	}

private:
	std::array<int, 2> ends{};
};

// Owned by COM references alone, so a run loop that releases a handler too
// early destroys it, and one that leaks a reference keeps it alive.
template<typename Interface> class Counted : public Interface {
public:
	explicit Counted(int &alive) : alive(alive) { ++alive; }

	tresult PLUGIN_API queryInterface(const TUID, void **object) override
	{
		*object = nullptr;
		return kNoInterface;
	}
	uint32 PLUGIN_API addRef() override { return ++references; }
	uint32 PLUGIN_API release() override
	{
		const uint32 remaining = --references;
		if (!remaining) {
			delete this;
		}
		return remaining;
	}

	uint32 references = 1;

protected:
	virtual ~Counted() { --alive; }

private:
	int &alive;
};

class EventHandler final : public Counted<Linux::IEventHandler> {
public:
	using Counted::Counted;
	void PLUGIN_API onFDIsSet(Linux::FileDescriptor fd) override
	{
		// Survives a run loop that frees the handler while it runs.
		const auto call = callback;
		call(fd);
	}
	std::function<void(int)> callback = [](int) {
	};
};

class TimerHandler final : public Counted<Linux::ITimerHandler> {
public:
	using Counted::Counted;
	void PLUGIN_API onTimer() override
	{
		const auto call = callback;
		call();
	}
	std::function<void()> callback = [] {
	};
};

// The deadline only bounds a failure.
bool pump_until(const std::function<bool()> &done)
{
	QTimer wake;
	wake.start(10);
	const QDeadlineTimer deadline(5000);
	while (!done()) {
		if (deadline.hasExpired()) {
			return false;
		}
		QCoreApplication::processEvents(QEventLoop::AllEvents | QEventLoop::WaitForMoreEvents);
	}
	return true;
}

// Give a source that should be silent several chances to be delivered.
void pump_quiet_period()
{
	int turns = 0;
	QTimer turn;
	QObject::connect(&turn, &QTimer::timeout, &turn, [&turns] { ++turns; });
	turn.start(5);
	pump_until([&turns] { return turns >= 4; });
}

void one_handler_on_two_descriptors()
{
	Loop loop;
	Pipe first;
	Pipe second;
	int alive = 0;
	int first_calls = 0;
	int second_calls = 0;
	auto *handler = new EventHandler(alive);
	handler->callback = [&](int fd) {
		Pipe::consume(fd);
		++(fd == first.fd() ? first_calls : second_calls);
	};

	check("two_fds.register_first", loop->registerEventHandler(handler, first.fd()), kResultTrue);
	check("two_fds.register_second", loop->registerEventHandler(handler, second.fd()), kResultTrue);
	check("two_fds.references", handler->references, 3);
	first.signal();
	check("two_fds.first_delivered", pump_until([&] { return first_calls == 1; }), true);
	check("two_fds.second_not_called", second_calls, 0);
	second.signal();
	check("two_fds.second_delivered", pump_until([&] { return second_calls == 1; }), true);

	check("two_fds.unregister", loop->unregisterEventHandler(handler), kResultTrue);
	check("two_fds.references_after", handler->references, 1);
	check("two_fds.unregister_again", loop->unregisterEventHandler(handler), kResultFalse);
	first.signal();
	second.signal();
	pump_quiet_period();
	check("two_fds.calls_after", first_calls + second_calls, 2);
	handler->release();
	check("two_fds.alive", alive, 0);
}

void rejected_descriptors()
{
	Loop loop;
	Pipe pipe;
	int alive = 0;
	int owner_calls = 0;
	int other_calls = 0;
	auto *owner = new EventHandler(alive);
	auto *other = new EventHandler(alive);
	owner->callback = [&](int fd) {
		Pipe::consume(fd);
		++owner_calls;
	};
	other->callback = [&](int) {
		++other_calls;
	};

	check("reject_fd.null_handler", loop->registerEventHandler(nullptr, pipe.fd()), kInvalidArgument);
	check("reject_fd.negative", loop->registerEventHandler(owner, -1), kInvalidArgument);
	check("reject_fd.register", loop->registerEventHandler(owner, pipe.fd()), kResultTrue);
	check("reject_fd.same_handler", loop->registerEventHandler(owner, pipe.fd()), kInvalidArgument);
	check("reject_fd.other_handler", loop->registerEventHandler(other, pipe.fd()), kInvalidArgument);
	check("reject_fd.owner_references", owner->references, 2);
	check("reject_fd.other_references", other->references, 1);
	check("reject_fd.unregister_null", loop->unregisterEventHandler(nullptr), kInvalidArgument);
	check("reject_fd.unregister_unknown", loop->unregisterEventHandler(other), kResultFalse);
	pipe.signal();
	check("reject_fd.owner_delivered", pump_until([&] { return owner_calls == 1; }), true);
	check("reject_fd.other_not_called", other_calls, 0);

	// The descriptor is free again once its owner is gone.
	check("reject_fd.unregister", loop->unregisterEventHandler(owner), kResultTrue);
	check("reject_fd.reuse", loop->registerEventHandler(other, pipe.fd()), kResultTrue);
	check("reject_fd.reuse_unregister", loop->unregisterEventHandler(other), kResultTrue);
	owner->release();
	other->release();
	check("reject_fd.alive", alive, 0);
}

void timers()
{
	Loop loop;
	int alive = 0;
	int calls = 0;
	auto *timer = new TimerHandler(alive);
	auto *unknown = new TimerHandler(alive);
	timer->callback = [&] {
		++calls;
	};

	check("timer.null_handler", loop->registerTimer(nullptr, 1), kInvalidArgument);
	check("timer.zero_interval", loop->registerTimer(timer, 0), kInvalidArgument);
	check("timer.register", loop->registerTimer(timer, 1), kResultTrue);
	check("timer.duplicate", loop->registerTimer(timer, 2), kResultFalse);
	check("timer.references", timer->references, 2);
	check("timer.unregister_null", loop->unregisterTimer(nullptr), kInvalidArgument);
	check("timer.unregister_unknown", loop->unregisterTimer(unknown), kResultFalse);
	check("timer.repeats", pump_until([&] { return calls >= 2; }), true);

	check("timer.unregister", loop->unregisterTimer(timer), kResultTrue);
	check("timer.references_after", timer->references, 1);
	const int stopped_at = calls;
	pump_quiet_period();
	check("timer.calls_after", calls - stopped_at, 0);
	check("timer.unregister_again", loop->unregisterTimer(timer), kResultFalse);
	timer->release();
	unknown->release();
	check("timer.alive", alive, 0);
}

// The handler gives up its registration and its own reference inside the
// callback. Only the reference held for the dispatch keeps it alive until the
// callback returns.
void self_unregistration()
{
	Loop loop;
	Pipe pipe;
	int alive = 0;
	int calls = 0;
	int alive_in_callback = 0;
	tresult result = kResultFalse;

	auto *event = new EventHandler(alive);
	event->callback = [&, event](int) {
		// The byte stays unread, so a source left enabled would fire again.
		result = loop->unregisterEventHandler(event);
		event->release();
		alive_in_callback = alive;
		++calls;
	};
	check("self_fd.register", loop->registerEventHandler(event, pipe.fd()), kResultTrue);
	pipe.signal();
	check("self_fd.delivered", pump_until([&] { return calls > 0; }), true);
	pump_quiet_period();
	check("self_fd.unregister", result, kResultTrue);
	check("self_fd.alive_in_callback", alive_in_callback, 1);
	check("self_fd.calls", calls, 1);
	check("self_fd.alive", alive, 0);

	calls = 0;
	alive_in_callback = 0;
	result = kResultFalse;
	auto *timer = new TimerHandler(alive);
	timer->callback = [&, timer] {
		result = loop->unregisterTimer(timer);
		timer->release();
		alive_in_callback = alive;
		++calls;
	};
	check("self_timer.register", loop->registerTimer(timer, 1), kResultTrue);
	check("self_timer.delivered", pump_until([&] { return calls > 0; }), true);
	pump_quiet_period();
	check("self_timer.unregister", result, kResultTrue);
	check("self_timer.alive_in_callback", alive_in_callback, 1);
	check("self_timer.calls", calls, 1);
	check("self_timer.alive", alive, 0);
}

// Two descriptors become ready together and the first handler to run removes
// the other. The activation Qt already collected must not reach it.
void pending_activation_of_removed_handler()
{
	Loop loop;
	Pipe first;
	Pipe second;
	int alive = 0;
	int calls = 0;
	std::array<EventHandler *, 2> handlers = {new EventHandler(alive), new EventHandler(alive)};
	for (size_t i = 0; i < handlers.size(); ++i) {
		handlers[i]->callback = [&, other = handlers[1 - i]](int fd) {
			Pipe::consume(fd);
			loop->unregisterEventHandler(other);
			++calls;
		};
	}
	check("pending_fd.register_first", loop->registerEventHandler(handlers[0], first.fd()), kResultTrue);
	check("pending_fd.register_second", loop->registerEventHandler(handlers[1], second.fd()), kResultTrue);
	first.signal();
	second.signal();
	check("pending_fd.delivered", pump_until([&] { return calls > 0; }), true);
	pump_quiet_period();
	check("pending_fd.calls", calls, 1);
	loop.destroy();
	for (auto *handler : handlers) {
		handler->release();
	}
	check("pending_fd.alive", alive, 0);
}

// The descriptor is readable and the timer is overdue when the host goes away.
void teardown_with_pending_activation()
{
	Loop loop;
	Pipe pipe;
	int alive = 0;
	int calls = 0;
	auto *event = new EventHandler(alive);
	auto *timer = new TimerHandler(alive);
	event->callback = [&](int) {
		++calls;
	};
	timer->callback = [&] {
		++calls;
	};
	check("teardown.register_fd", loop->registerEventHandler(event, pipe.fd()), kResultTrue);
	check("teardown.register_timer", loop->registerTimer(timer, 1), kResultTrue);
	// Let Qt start watching both sources before they become ready.
	QCoreApplication::processEvents();
	calls = 0;
	pipe.signal();
	QDeadlineTimer overdue(5);
	while (!overdue.hasExpired()) {
		usleep(1000);
	}

	loop.destroy();
	check("teardown.event_references", event->references, 1);
	check("teardown.timer_references", timer->references, 1);
	pump_quiet_period();
	check("teardown.calls_after", calls, 0);
	event->release();
	timer->release();
	check("teardown.alive", alive, 0);
}
} // namespace

int main(int argc, char **argv)
{
	QCoreApplication app(argc, argv);
	one_handler_on_two_descriptors();
	rejected_descriptors();
	timers();
	self_unregistration();
	pending_activation_of_removed_handler();
	teardown_with_pending_activation();
	std::printf("VST3_RUN_LOOP complete\n");
	return failures ? 1 : 0;
}
