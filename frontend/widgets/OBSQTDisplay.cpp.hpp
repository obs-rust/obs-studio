#include "frontend/build/frontend-widgets-obsqtdisplay.pch.hpp"

static inline long long display_color_to_int(const QColor &color)
{
	auto shift = [&](int val, int shift) {
		return static_cast<long long>(static_cast<unsigned>(val & 0xff)) << shift;
	};

	return shift(color.red(), 0) | shift(color.green(), 8) | shift(color.blue(), 16) | shift(color.alpha(), 24);
}

static inline QColor rgba_to_color(uint32_t rgba)
{
	return QColor::fromRgb(static_cast<int>(rgba & 0xFF), static_cast<int>((rgba >> 8) & 0xFF),
			       static_cast<int>((rgba >> 16) & 0xFF), static_cast<int>((rgba >> 24) & 0xFF));
}

static bool QTToGSWindow(QWindow *window, gs_window &gswindow)
{
	return FillPlatformGraphicsWindow(window, gswindow);
}

OBSQTDisplay::OBSQTDisplay(QWidget *parent, Qt::WindowFlags flags) : QWidget(parent, flags)
{
	setAttribute(Qt::WA_PaintOnScreen);
	setAttribute(Qt::WA_StaticContents);
	setAttribute(Qt::WA_NoSystemBackground);
	setAttribute(Qt::WA_OpaquePaintEvent);
	setAttribute(Qt::WA_DontCreateNativeAncestors);
	setAttribute(Qt::WA_NativeWindow);

	auto windowVisible = [this](bool visible) {
		if (!visible) {
			if (PlatformResetsHiddenDisplay()) {
				display = nullptr;
			}
			return;
		}

		if (!display) {
			CreateDisplay();
		} else {
			QSize size = GetPixelSize(this);
			obs_display_resize(display, static_cast<uint32_t>(size.width()),
					   static_cast<uint32_t>(size.height()));
		}
	};

	auto screenChanged = [this](QScreen *) {
		CreateDisplay();

		QSize size = GetPixelSize(this);
		obs_display_resize(display, static_cast<uint32_t>(size.width()), static_cast<uint32_t>(size.height()));

		/* A screen with another pixel ratio changes the size in pixels
		 * but sends no resize event (macOS keeps the size in points), so
		 * report it as one: the studio-mode program view and every
		 * other display lays out on DisplayResized (#4010). */
		emit DisplayResized();
	};

	connect(windowHandle(), &QWindow::visibleChanged, this, windowVisible);
	connect(windowHandle(), &QWindow::visibleChanged, this, &OBSQTDisplay::OnWindowVisibleChanged);
	connect(windowHandle(), &QWindow::screenChanged, this, screenChanged);

	windowHandle()->installEventFilter(new SurfaceEventFilter(this));
	new NativeChildPosition(this);
	InstallWindowFilter();
}

OBSQTDisplay::~OBSQTDisplay()
{
	/* ~QWidget() destroys the window after this body has run, and the
	 * window's signals (visibleChanged, screenChanged, destroyed) would
	 * still call into the half-destroyed display (#7376). */
	if (QWindow *win = windowHandle()) {
		disconnect(win, nullptr, this, nullptr);
	}
	if (watchedWindow) {
		disconnect(watchedWindow, nullptr, this, nullptr);
		watchedWindow->removeEventFilter(this);
		watchedWindow = nullptr;
	}
	visibilityPolicy.OnDisplayDestroyed();
	display = nullptr;
}

void OBSQTDisplay::InstallWindowFilter()
{
	QWindow *win = windowHandle();
	if (win == watchedWindow) {
		return;
	}
	if (watchedWindow) {
		watchedWindow->removeEventFilter(this);
		disconnect(watchedWindow, &QObject::destroyed, this, nullptr);
	}
	watchedWindow = win;
	if (watchedWindow) {
		watchedWindow->installEventFilter(this);
		connect(watchedWindow, &QObject::destroyed, this, [this](QObject *obj) {
			if (watchedWindow == obj) {
				watchedWindow = nullptr;
			}
		});
	}
}

void OBSQTDisplay::ApplyDisplayEnableAction(DisplayEnableAction action)
{
	if (!display) {
		return;
	}

	switch (action) {
	case DisplayEnableAction::Enable:
		obs_display_set_enabled(display, true);
		break;
	case DisplayEnableAction::Disable:
		obs_display_set_enabled(display, false);
		break;
	case DisplayEnableAction::None:
		break;
	}
}

void OBSQTDisplay::SyncDisplayVisibility()
{
	QWindow *win = windowHandle();
	const bool isExposed = win ? win->isExposed() : false;
	const bool isMinimized = window() ? window()->isMinimized() : false;
	const bool currentEnabled = display ? obs_display_enabled(display) : false;

	ApplyDisplayEnableAction(
		visibilityPolicy.UpdateVisibility(isVisible(), isExposed, isMinimized, currentEnabled));
}

void OBSQTDisplay::OnWindowVisibleChanged(bool visible)
{
	if (!visible && !display) {
		visibilityPolicy.OnDisplayDestroyed();
		return;
	}
	if (!display) {
		return;
	}
	QWindow *win = windowHandle();
	const bool isExposed = win ? win->isExposed() : false;
	const bool isMinimized = window() ? window()->isMinimized() : false;
	ApplyDisplayEnableAction(visibilityPolicy.UpdateVisibility(visible && isVisible(), isExposed, isMinimized,
								   obs_display_enabled(display)));
}

void OBSQTDisplay::SetDisplayEnabled(bool enable)
{
	ApplyDisplayEnableAction(visibilityPolicy.SetRequestedEnabled(enable));
}

QColor OBSQTDisplay::GetDisplayBackgroundColor() const
{
	return rgba_to_color(backgroundColor);
}

void OBSQTDisplay::SetDisplayBackgroundColor(const QColor &color)
{
	uint32_t newBackgroundColor = (uint32_t)display_color_to_int(color);

	if (newBackgroundColor != backgroundColor) {
		backgroundColor = newBackgroundColor;
		UpdateDisplayBackgroundColor();
	}
}

void OBSQTDisplay::UpdateDisplayBackgroundColor()
{
	obs_display_set_background_color(display, backgroundColor);
}

void OBSQTDisplay::CreateDisplay()
{
	if (display) {
		return;
	}

	if (destroying) {
		return;
	}

	if (!windowHandle()->isExposed()) {
		return;
	}

	QSize size = GetPixelSize(this);

	gs_init_data info = {};
	info.cx = static_cast<uint32_t>(size.width());
	info.cy = static_cast<uint32_t>(size.height());
	info.format = GS_BGRA;
	info.zsformat = GS_ZS_NONE;

	if (!QTToGSWindow(windowHandle(), info.window)) {
		return;
	}

	display = obs_display_create(&info, backgroundColor);

	emit DisplayCreated(this);

	if (display) {
		QWindow *win = windowHandle();
		const bool isExposed = win ? win->isExposed() : false;
		const bool isMinimized = window() ? window()->isMinimized() : false;
		ApplyDisplayEnableAction(visibilityPolicy.OnDisplayCreated(obs_display_enabled(display), isVisible(),
									   isExposed, isMinimized));
	}
}

void OBSQTDisplay::paintEvent(QPaintEvent *event)
{
	CreateDisplay();

	QWidget::paintEvent(event);
}

void OBSQTDisplay::moveEvent(QMoveEvent *event)
{
	QWidget::moveEvent(event);

	OnMove();
}

bool OBSQTDisplay::nativeEvent(const QByteArray &, void *message, qintptr *)
{
	HandlePlatformDisplayNativeEvent(this, message);
	return false;
}

void OBSQTDisplay::resizeEvent(QResizeEvent *event)
{
	QWidget::resizeEvent(event);

	CreateDisplay();

	if (isVisible() && display) {
		QSize size = GetPixelSize(this);
		obs_display_resize(display, static_cast<uint32_t>(size.width()), static_cast<uint32_t>(size.height()));
	}

	emit DisplayResized();
}

void OBSQTDisplay::showEvent(QShowEvent *event)
{
	QWidget::showEvent(event);
	InstallWindowFilter();
	SyncDisplayVisibility();
}

void OBSQTDisplay::hideEvent(QHideEvent *event)
{
	QWidget::hideEvent(event);
	if (display) {
		QWindow *win = windowHandle();
		const bool isExposed = win ? win->isExposed() : false;
		const bool isMinimized = window() ? window()->isMinimized() : false;
		ApplyDisplayEnableAction(
			visibilityPolicy.UpdateVisibility(false, isExposed, isMinimized, obs_display_enabled(display)));
	}
}

void OBSQTDisplay::changeEvent(QEvent *event)
{
	QWidget::changeEvent(event);
	if (event->type() == QEvent::WindowStateChange) {
		SyncDisplayVisibility();
	}
}

bool OBSQTDisplay::eventFilter(QObject *obj, QEvent *event)
{
	if (obj == watchedWindow && event->type() == QEvent::Expose) {
		if (watchedWindow->isExposed() && !display && isVisible()) {
			CreateDisplay();
		}
		SyncDisplayVisibility();
	}

	return QWidget::eventFilter(obj, event);
}

QPaintEngine *OBSQTDisplay::paintEngine() const
{
	return nullptr;
}

void OBSQTDisplay::OnMove()
{
	if (display) {
		obs_display_update_color_space(display);
	}
}

void OBSQTDisplay::OnDisplayChange()
{
	if (display) {
		obs_display_update_color_space(display);
	}
}
