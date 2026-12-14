#pragma once

#include <QMetaObject>
#include <QObject>
#include <QThread>

#include <chrono>
#include <future>
#include <memory>
#include <utility>

/* How OBSStudioAPI runs a frontend API call that changes state the caller
 * can read back right away (creating, duplicating or removing a profile)
 * on the UI thread, where `ui` (the main window) lives:
 * - on the UI thread the call runs at once;
 * - from another thread (an obs-websocket request, a plugin's worker) the
 *   caller waits until the UI thread has run it, so what it reads next (the
 *   profile list, the current profile's settings) is the new state;
 * - when `must_not_wait` is true (libobs's graphics, audio and destroy
 *   threads, which activating a profile can wait for) the call is queued
 *   and the caller does not wait. */
template<typename Fn> void RunFrontendApiCall(QObject *ui, Fn &&fn, bool must_not_wait)
{
	Qt::ConnectionType type = Qt::DirectConnection;
	if (QThread::currentThread() != ui->thread()) {
		type = must_not_wait ? Qt::QueuedConnection : Qt::BlockingQueuedConnection;
	}

	QMetaObject::invokeMethod(ui, std::forward<Fn>(fn), type);
}

/* RunFrontendApiCall() for a call that hands nothing back: the caller stops
 * waiting after `limit`, and the call still runs later. For a caller the UI
 * thread can itself be waiting for: obs-websocket's Stop() waits for its
 * request threads on the UI thread (#1344). `fn` must not refer to the
 * caller's stack. Returns whether the call has run. */
template<typename Fn>
bool RunFrontendApiCallFor(QObject *ui, Fn &&fn, bool must_not_wait, std::chrono::milliseconds limit)
{
	if (must_not_wait || QThread::currentThread() == ui->thread()) {
		RunFrontendApiCall(ui, std::forward<Fn>(fn), must_not_wait);
		return !must_not_wait;
	}

	/* Only the queued call owns the promise, so dropping the call (`ui` is
	 * gone) wakes the caller too. */
	auto ran = std::make_shared<std::promise<bool>>();
	std::future<bool> result = ran->get_future();
	QMetaObject::invokeMethod(
		ui,
		[fn = std::forward<Fn>(fn), ran = std::move(ran)]() mutable {
			fn();
			ran->set_value(true);
		},
		Qt::QueuedConnection);

	if (result.wait_for(limit) != std::future_status::ready) {
		return false;
	}
	try {
		return result.get();
	} catch (const std::future_error &) {
		return false;
	}
}
