#pragma once

#include "frontend/utility/UpdateBadgePolicy.hpp"

#include <QPushButton>
#include <QString>

class QEvent;
class QHideEvent;
class QPaintEvent;
class QShowEvent;
class QTimer;

class UpdateBadgeButton : public QPushButton {
	Q_OBJECT

public:
	explicit UpdateBadgeButton(QWidget *parent = nullptr);
	~UpdateBadgeButton() override;

	void SetUpdateAvailable(const QString &label, const QString &tooltip, const QString &accessibleName);
	void ClearUpdateAvailable();
	void SetReducedMotion(bool reduced);

	bool IsUpdateAvailable() const { return state.updateAvailable; }
	bool IsAnimating() const;
	bool ReducedMotion() const { return state.reducedMotion; }
	float AnimationPhase() const { return animationPhase; }

protected:
	void paintEvent(QPaintEvent *event) override;
	void showEvent(QShowEvent *event) override;
	void hideEvent(QHideEvent *event) override;
	bool eventFilter(QObject *watched, QEvent *event) override;

private:
	void ApplyAnimationTimer();
	void AdvanceAnimationTick();
	void AttachWindowFilter();
	void DetachWindowFilter();

	UpdateBadgePolicy::State state;
	QTimer *animationTimer = nullptr;
	QWidget *watchedWindow = nullptr;
	float animationPhase = 0.0f;
};
