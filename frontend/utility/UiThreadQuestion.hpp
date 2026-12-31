#pragma once

#include <QEventLoop>
#include <QMetaObject>
#include <QThread>

#include <functional>

/* The answer to a question; call it once, on the UI thread. */
using UiAnswer = std::function<void(int)>;

/* Asks the user something from a worker thread and waits for the answer.
 * `show` runs on the UI thread, which `context` belongs to. */
inline int AskOnUiThread(QObject *context, int noAnswer, const std::function<void(const UiAnswer &)> &show)
{
	int result = noAnswer;
	auto ask = [&]() {
		QEventLoop loop;
		show([&](int answer) {
			result = answer;
			loop.quit();
		});
		loop.exec();
	};
	QMetaObject::invokeMethod(context, ask, Qt::BlockingQueuedConnection);
	return result;
}
