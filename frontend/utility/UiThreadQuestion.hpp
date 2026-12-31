#pragma once

#include <QMetaObject>
#include <QThread>

#include <chrono>
#include <condition_variable>
#include <functional>
#include <memory>
#include <mutex>
#include <optional>

/* The answer to a question. Only the first call counts, and a call after the
 * asking thread has ended does nothing. */
using UiAnswer = std::function<void(int)>;

/* Asks the user something from a worker thread and waits for the answer.
 *
 * `show` runs on the UI thread, which `context` belongs to. It opens the
 * dialog and returns; the dialog calls the answer when it closes. `context`
 * must live until this returns.
 *
 * The UI thread may wait for this thread to end: OBSBasic::closeWindow() does.
 * It calls requestInterruption() first, and this returns `noAnswer` then, also
 * when the question is still open. A question that was not shown yet is never
 * shown. With Qt::BlockingQueuedConnection both threads waited forever
 * (#8381). */
inline int AskOnUiThread(QObject *context, int noAnswer, const std::function<void(const UiAnswer &)> &show)
{
	struct Question {
		std::mutex mutex;
		std::condition_variable answered;
		std::optional<int> answer;
	};
	auto question = std::make_shared<Question>();

	const UiAnswer reply = [question](int answer) {
		const std::lock_guard lock(question->mutex);
		if (!question->answer) {
			question->answer = answer;
			question->answered.notify_one();
		}
	};

	QMetaObject::invokeMethod(
		context,
		[question, reply, show]() {
			{
				const std::lock_guard lock(question->mutex);
				if (question->answer) {
					return;
				}
			}
			show(reply);
		},
		Qt::QueuedConnection);

	std::unique_lock lock(question->mutex);
	while (!question->answer) {
		if (QThread::currentThread()->isInterruptionRequested()) {
			question->answer = noAnswer;
			break;
		}
		question->answered.wait_for(lock, std::chrono::milliseconds(50));
	}
	return *question->answer;
}
