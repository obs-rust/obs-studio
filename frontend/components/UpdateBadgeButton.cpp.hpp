#include "frontend/build/frontend-components-updatebadge.pch.hpp"

namespace {

QColor ColorFromRgb24(uint32_t rgb)
{
	return QColor(static_cast<int>((rgb >> 16) & 0xff), static_cast<int>((rgb >> 8) & 0xff),
		      static_cast<int>(rgb & 0xff));
}

} // namespace

UpdateBadgeButton::UpdateBadgeButton(QWidget *parent) : QPushButton(parent)
{
	setObjectName("updateBadgeButton");
	setFlat(true);
	setCursor(Qt::PointingHandCursor);
	setFocusPolicy(Qt::StrongFocus);
	setSizePolicy(QSizePolicy::Fixed, QSizePolicy::Fixed);

	animationTimer = new QTimer(this);
	connect(animationTimer, &QTimer::timeout, this, &UpdateBadgeButton::AdvanceAnimationTick);

	/* Hidden by default with zero running timers (#1273, #6578). */
	hide();
}

UpdateBadgeButton::~UpdateBadgeButton()
{
	DetachWindowFilter();
}

void UpdateBadgeButton::SetUpdateAvailable(const QString &label, const QString &tooltip, const QString &accessibleName)
{
	state.updateAvailable = true;
	setText(label);
	setToolTip(tooltip);
	setAccessibleName(accessibleName);
	setAccessibleDescription(tooltip);

	QFont boldFont = font();
	boldFont.setBold(true);
	const QFontMetrics fm(boldFont);
	const int pillWidth = fm.horizontalAdvance(label) + 18;
	const int pillHeight = std::max(fm.height() + 4, 20);
	setFixedSize(pillWidth, pillHeight);

	AttachWindowFilter();
	show();
	state.widgetShown = isVisible();
	if (watchedWindow) {
		state.windowMinimized = watchedWindow->isMinimized();
	}
	ApplyAnimationTimer();
	update();
}

void UpdateBadgeButton::ClearUpdateAvailable()
{
	state.updateAvailable = false;
	animationPhase = 0.0f;
	ApplyAnimationTimer();
	hide();
	setText(QString());
	setToolTip(QString());
	setAccessibleName(QString());
	setAccessibleDescription(QString());
}

void UpdateBadgeButton::SetReducedMotion(bool reduced)
{
	if (state.reducedMotion == reduced) {
		return;
	}
	state.reducedMotion = reduced;
	ApplyAnimationTimer();
	update();
}

bool UpdateBadgeButton::IsAnimating() const
{
	return animationTimer && animationTimer->isActive();
}

void UpdateBadgeButton::paintEvent(QPaintEvent *)
{
	QPainter painter(this);
	painter.setRenderHint(QPainter::Antialiasing, true);

	const QRectF bounds = QRectF(rect()).adjusted(0.5, 0.5, -0.5, -0.5);
	const qreal radius = 4.0;
	QPainterPath pill;
	pill.addRoundedRect(bounds, radius, radius);

	QColor base = ColorFromRgb24(UpdateBadgePolicy::kColorBaseRgb);
	QColor mid = ColorFromRgb24(UpdateBadgePolicy::kColorMidRgb);
	QColor highlight = ColorFromRgb24(UpdateBadgePolicy::kColorHighlightRgb);

	if (isDown()) {
		base = base.darker(115);
		mid = mid.darker(115);
		highlight = highlight.darker(110);
	} else if (underMouse()) {
		base = base.lighter(108);
		mid = mid.lighter(108);
		highlight = highlight.lighter(108);
	}

	QLinearGradient gradient(bounds.topLeft(), bounds.topRight());
	if (UpdateBadgePolicy::ShouldAnimate(state)) {
		/* Sweeping subtle sheen band across the pill width. */
		const qreal center = static_cast<qreal>(animationPhase);
		const qreal band = 0.22;
		const qreal left = std::max(0.0, center - band);
		const qreal right = std::min(1.0, center + band);
		gradient.setColorAt(0.0, base);
		if (left > 0.01) {
			gradient.setColorAt(left, mid);
		}
		gradient.setColorAt(std::clamp(center, 0.0, 1.0), highlight);
		if (right < 0.99) {
			gradient.setColorAt(right, mid);
		}
		gradient.setColorAt(1.0, base);
	} else {
		gradient.setColorAt(0.0, base);
		gradient.setColorAt(1.0, mid);
	}

	painter.fillPath(pill, gradient);

	/* Crisp subtle border (accented when keyboard-focused). */
	QPen borderPen(hasFocus() ? QColor(255, 255, 255, 235) : QColor(255, 224, 196, 110));
	borderPen.setWidthF(hasFocus() ? 1.5 : 1.0);
	painter.setPen(borderPen);
	painter.drawPath(pill);

	QFont boldFont = font();
	boldFont.setBold(true);
	painter.setFont(boldFont);
	painter.setPen(QColor(255, 255, 255));
	painter.drawText(rect(), Qt::AlignCenter, text());
}

void UpdateBadgeButton::showEvent(QShowEvent *event)
{
	QPushButton::showEvent(event);
	AttachWindowFilter();
	state.widgetShown = true;
	if (watchedWindow) {
		state.windowMinimized = watchedWindow->isMinimized();
	}
	ApplyAnimationTimer();
}

void UpdateBadgeButton::hideEvent(QHideEvent *event)
{
	QPushButton::hideEvent(event);
	state.widgetShown = false;
	ApplyAnimationTimer();
}

bool UpdateBadgeButton::eventFilter(QObject *watched, QEvent *event)
{
	if (watched == watchedWindow && event && event->type() == QEvent::WindowStateChange) {
		state.windowMinimized = watchedWindow->isMinimized();
		ApplyAnimationTimer();
	}
	return QPushButton::eventFilter(watched, event);
}

void UpdateBadgeButton::ApplyAnimationTimer()
{
	if (!animationTimer) {
		return;
	}
	const int interval = UpdateBadgePolicy::AnimationIntervalMs(state);
	if (interval <= 0) {
		if (animationTimer->isActive()) {
			animationTimer->stop();
		}
	} else if (!animationTimer->isActive()) {
		animationTimer->start(interval);
	}
}

void UpdateBadgeButton::AdvanceAnimationTick()
{
	animationPhase = UpdateBadgePolicy::AdvancePhase(animationPhase);
	update();
}

void UpdateBadgeButton::AttachWindowFilter()
{
	QWidget *win = window();
	if (win == watchedWindow) {
		return;
	}
	DetachWindowFilter();
	watchedWindow = win;
	if (watchedWindow) {
		watchedWindow->installEventFilter(this);
	}
}

void UpdateBadgeButton::DetachWindowFilter()
{
	if (watchedWindow) {
		watchedWindow->removeEventFilter(this);
		watchedWindow = nullptr;
	}
}
