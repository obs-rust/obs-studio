#pragma once

#include <QCursor>
#include <QGuiApplication>
#include <QList>
#include <QRect>
#include <QScreen>
#include <QWidget>
#include <QTimer>

#include <algorithm>

/* All coordinates are logical pixels. The first screen is the primary fallback. */
inline QRect ScreenWithLargestOverlap(const QRect &rect, const QList<QRect> &screens)
{
	QRect target;
	qint64 largestOverlap = 0;
	for (const QRect &screen : screens) {
		const QRect overlap = screen.isEmpty() ? QRect() : rect.intersected(screen);
		const qint64 area = qint64(overlap.width()) * overlap.height();
		if (area > largestOverlap) {
			largestOverlap = area;
			target = screen;
		}
	}
	return target;
}

inline QRect FirstScreenWhere(const QList<QRect> &screens, bool (*accept)(const QRect &, QPoint), QPoint point)
{
	const auto found = std::find_if(screens.cbegin(), screens.cend(),
					[&](const QRect &screen) { return accept(screen, point); });
	return found == screens.cend() ? QRect() : *found;
}

inline QRect FitTargetScreen(const QRect &rect, const QList<QRect> &screens, QPoint fallback)
{
	QRect target = ScreenWithLargestOverlap(rect, screens);
	if (target.isEmpty()) {
		target = FirstScreenWhere(
			screens, [](const QRect &screen, QPoint point) { return screen.contains(point); }, fallback);
	}
	if (target.isEmpty()) {
		target = FirstScreenWhere(
			screens, [](const QRect &screen, QPoint) { return !screen.isEmpty(); }, fallback);
	}
	return target;
}

inline QRect FitWindowToScreens(QRect rect, const QList<QRect> &screens, QPoint fallback)
{
	const QRect target = FitTargetScreen(rect, screens, fallback);
	if (target.isEmpty()) {
		return rect;
	}
	rect.setSize(rect.size().boundedTo(target.size()));
	rect.moveLeft(std::clamp(rect.left(), target.left(), target.right() - rect.width() + 1));
	rect.moveTop(std::clamp(rect.top(), target.top(), target.bottom() - rect.height() + 1));
	return rect;
}

/* Fit the entire frame, then translate back to QWidget's client geometry. */
inline void FitWindowToCurrentScreens(QWidget *window)
{
	/* Obtain decoration margins even if the window has not been mapped yet. */
	(void)window->winId();
	QList<QRect> screens;
	if (QScreen *primary = QGuiApplication::primaryScreen()) {
		screens.append(primary->availableGeometry());
	}
	const QList<QScreen *> allScreens = QGuiApplication::screens();
	for (QScreen *screen : allScreens) {
		if (screen != QGuiApplication::primaryScreen()) {
			screens.append(screen->availableGeometry());
		}
	}
	const QRect client = window->geometry();
	const QRect frame = window->frameGeometry();
	const QMargins margins(client.left() - frame.left(), client.top() - frame.top(), frame.right() - client.right(),
			       frame.bottom() - client.bottom());
	const QPoint cursor = QCursor::pos();
	QScreen *cursorScreen = QGuiApplication::screenAt(cursor);
	/* A tray click can be in a panel excluded from availableGeometry(). */
	const QPoint fallback = cursorScreen ? cursorScreen->availableGeometry().center() : cursor;
	const QRect fitted = FitWindowToScreens(frame, screens, fallback);
	if (fitted != frame) {
		window->setGeometry(fitted.marginsRemoved(margins));
	}
}

/* The context disconnects every callback when its window is destroyed. New
 * screens need their own availableGeometryChanged connection as well. */
inline void WatchWindowScreenGeometry(QWidget *window)
{
	auto refit = [window]() {
		if (window->isVisible() && !window->isMaximized() && !window->isFullScreen()) {
			FitWindowToCurrentScreens(window);
		}
	};
	auto watch = [window, refit](QScreen *screen) {
		QObject::connect(screen, &QScreen::availableGeometryChanged, window, refit);
	};
	const QList<QScreen *> screens = QGuiApplication::screens();
	for (QScreen *screen : screens) {
		watch(screen);
	}
	QObject::connect(qGuiApp, &QGuiApplication::screenAdded, window, watch);
	QObject::connect(qGuiApp, &QGuiApplication::screenRemoved, window, [window, refit]() {
		/* Qt has finished assigning windows to the surviving screens next turn. */
		QTimer::singleShot(0, window, refit);
	});
}
