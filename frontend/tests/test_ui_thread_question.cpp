/* Closing OBS while the update thread waits for an answer (obs-rust/obs-studio#8381).
 *
 * OBSBasic::closeWindow() runs on the UI thread and waits for the update
 * thread. The update thread waits for the UI thread to answer its dialog. Both
 * waited forever: Windows then ended OBS, and every next start showed the
 * "Crash Detected" prompt.
 *
 * QtCore only. A dialog is an answer that comes later, or never. */
#include "frontend/utility/UiThreadQuestion.hpp"

#include <QCoreApplication>
#include <QEventLoop>
#include <QTimer>

#include <atomic>
#include <cstdio>
#include <cstdlib>

static constexpr int NoAnswer = -1;

class Asker : public QThread {
public:
	std::atomic<int> result{-100};
	std::atomic<int> shown{0};
	UiAnswer pending;
	std::function<void()> onShow;

	void run() override
	{
		result = AskOnUiThread(this, NoAnswer, [this](const UiAnswer &answer) {
			shown++;
			pending = answer;
			if (onShow) {
				onShow();
			}
		});
	}
};

static void check(bool ok, const char *what)
{
	if (!ok) {
		std::fprintf(stderr, "FAILED: %s\n", what);
		/* A deadlocked thread cannot be joined: end here. */
		std::_Exit(1);
	}
}

/* What closeWindow() does, with an end. */
static bool stop(QThread &thread)
{
	thread.requestInterruption();
	return thread.wait(3000);
}

static void an_answer_reaches_the_thread()
{
	Asker asker;
	asker.onShow = [&]() {
		QTimer::singleShot(0, qApp, [&]() { asker.pending(7); });
	};
	QEventLoop loop;
	QObject::connect(&asker, &QThread::finished, &loop, &QEventLoop::quit);
	asker.start();
	loop.exec();
	check(asker.result == 7, "the thread gets the answer");
	check(asker.shown == 1, "the question is shown once");
}

static void closing_before_the_question_is_shown()
{
	Asker asker;
	asker.start();
	/* No event loop runs: the question stays in the queue. */
	check(stop(asker), "closing ends a thread whose question is not shown yet");
	check(asker.result == NoAnswer, "a question that was not shown has no answer");
	QCoreApplication::processEvents();
	check(asker.shown == 0, "nothing is shown after closing");
}

static void closing_while_the_question_is_open()
{
	Asker asker;
	QEventLoop loop;
	bool stopped = false;
	asker.onShow = [&]() {
		/* As WM_ENDSESSION: closing starts inside the dialog's event loop. */
		QTimer::singleShot(0, qApp, [&]() {
			stopped = stop(asker);
			check(stopped, "closing ends a thread whose question is open");
			loop.quit();
		});
	};
	asker.start();
	loop.exec();
	check(asker.result == NoAnswer, "an open question that closing ends has no answer");
	/* Closing then closes the dialog, which answers late. */
	asker.pending(7);
	check(asker.result == NoAnswer, "a late answer changes nothing");
}

int main(int argc, char **argv)
{
	QCoreApplication app(argc, argv);
	an_answer_reaches_the_thread();
	closing_before_the_question_is_shown();
	closing_while_the_question_is_open();
	std::puts("ok");
	return 0;
}
