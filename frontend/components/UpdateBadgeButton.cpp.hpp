#include "frontend/build/frontend-components-updatebadge.pch.hpp"

/* RED stub for #6911: intentionally inert until the GREEN commit. */

UpdateBadgeButton::UpdateBadgeButton(QWidget *parent) : QPushButton(parent) {}

UpdateBadgeButton::~UpdateBadgeButton() = default;

void UpdateBadgeButton::SetUpdateAvailable(const QString &, const QString &, const QString &) {}

void UpdateBadgeButton::ClearUpdateAvailable() {}

void UpdateBadgeButton::SetReducedMotion(bool) {}

bool UpdateBadgeButton::IsAnimating() const
{
	return false;
}

void UpdateBadgeButton::paintEvent(QPaintEvent *event)
{
	QPushButton::paintEvent(event);
}

void UpdateBadgeButton::showEvent(QShowEvent *event)
{
	QPushButton::showEvent(event);
}

void UpdateBadgeButton::hideEvent(QHideEvent *event)
{
	QPushButton::hideEvent(event);
}

bool UpdateBadgeButton::eventFilter(QObject *watched, QEvent *event)
{
	return QPushButton::eventFilter(watched, event);
}

void UpdateBadgeButton::ApplyAnimationTimer() {}

void UpdateBadgeButton::AdvanceAnimationTick() {}

void UpdateBadgeButton::AttachWindowFilter() {}

void UpdateBadgeButton::DetachWindowFilter() {}
