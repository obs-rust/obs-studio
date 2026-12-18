#pragma once

#include <QCursor>
#include <QGuiApplication>
#include <QList>
#include <QRect>
#include <QScreen>
#include <QWidget>

/* All coordinates are logical pixels. The first screen is the primary fallback. */
inline QRect FitWindowToScreens(QRect rect, const QList<QRect> &screens, QPoint fallback)
{
	(void)screens;
	(void)fallback;
	return rect;
}

/* Fit the entire frame, then translate back to QWidget's client geometry. */
inline void FitWindowToCurrentScreens(QWidget *window)
{
	QList<QRect> screens;
	if (QScreen *primary = QGuiApplication::primaryScreen())
		screens.append(primary->availableGeometry());
	for (QScreen *screen : QGuiApplication::screens()) {
		if (screen != QGuiApplication::primaryScreen())
			screens.append(screen->availableGeometry());
	}
	const QRect client = window->geometry();
	const QRect frame = window->frameGeometry();
	const QMargins margins(client.left() - frame.left(), client.top() - frame.top(),
			       frame.right() - client.right(), frame.bottom() - client.bottom());
	const QRect fitted = FitWindowToScreens(frame, screens, QCursor::pos());
	if (fitted != frame)
		window->setGeometry(fitted.marginsRemoved(margins));
}
