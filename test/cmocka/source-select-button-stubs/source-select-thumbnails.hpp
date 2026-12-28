/* Stands in for ThumbnailView and the app's thumbnail manager, for
 * test_source_select_button: the button only connects to a view and asks it
 * for its pixmap. */

#pragma once

#include <obs.h>

#include <QObject>
#include <QPixmap>
#include <QWidget>

class ThumbnailView : public QObject {
	Q_OBJECT

public:
	explicit ThumbnailView(QObject *parent) : QObject(parent) {}

	QPixmap getPixmap() const { return {}; }
	void setEnabled(bool) {}
	void requestUpdate() {}

signals:
	void updated(QPixmap pixmap);
};

struct SourceSelectTestThumbnails {
	ThumbnailView *createView(QWidget *parent, obs_source_t *) { return new ThumbnailView(parent); }
};

struct SourceSelectTestApp {
	SourceSelectTestThumbnails *thumbnails() { return &manager; }
	SourceSelectTestThumbnails manager;
};

inline SourceSelectTestApp *App()
{
	static SourceSelectTestApp app;
	return &app;
}
