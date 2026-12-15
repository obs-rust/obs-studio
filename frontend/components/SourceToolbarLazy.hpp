/******************************************************************************
    Copyright (C) 2026 by obs-rust contributors

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#pragma once

#include <QAbstractItemView>
#include <QComboBox>
#include <QEvent>
#include <QKeyEvent>
#include <QMouseEvent>
#include <QObject>
#include <QPointer>
#include <QString>

#include <atomic>
#include <cstdint>
#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <utility>

namespace SourceToolbarLazy {

enum class ContextBarRebuildAction {
	SkipHidden,
	ClearNoSource,
	ClearMinimized,
	ReuseExisting,
	Rebuild,
};

inline constexpr bool SelectCurrentSceneForcesContextBarRebuild()
{
	return false;
}

inline constexpr bool EagerLoadPropertiesOnConstruct()
{
	return false;
}

inline ContextBarRebuildAction DecideContextBarRebuild(bool containerVisible, bool sizeMinimized,
						       const void *currentSource, const void *targetSource, bool force)
{
	if (!containerVisible && !force) {
		return ContextBarRebuildAction::SkipHidden;
	}
	if (!targetSource) {
		return ContextBarRebuildAction::ClearNoSource;
	}
	if (sizeMinimized) {
		return ContextBarRebuildAction::ClearMinimized;
	}
	if (currentSource == targetSource && !force) {
		return ContextBarRebuildAction::ReuseExisting;
	}
	return ContextBarRebuildAction::Rebuild;
}

class ContextBarUpdateCoalescer {
public:
	bool Schedule(bool force)
	{
		forcePending = forcePending || force;
		if (pending) {
			return false;
		}
		pending = true;
		++scheduledCount;
		return true;
	}

	std::optional<bool> Consume()
	{
		if (!pending) {
			return std::nullopt;
		}
		const bool force = forcePending;
		pending = false;
		forcePending = false;
		return force;
	}

	void CancelSubsumed(bool executedForce)
	{
		if (!pending) {
			return;
		}
		if (executedForce || !forcePending) {
			pending = false;
			forcePending = false;
		}
	}

	void Reset()
	{
		pending = false;
		forcePending = false;
	}

	bool IsPending() const { return pending; }
	bool IsForcePending() const { return forcePending; }
	uint64_t ScheduledCount() const { return scheduledCount; }

private:
	bool pending = false;
	bool forcePending = false;
	uint64_t scheduledCount = 0;
};

struct PropertyLoadToken {
	uint64_t generation = 0;
	std::weak_ptr<std::atomic<uint64_t>> currentGeneration;

	bool IsStale() const
	{
		if (generation == 0) {
			return true;
		}
		std::shared_ptr<std::atomic<uint64_t>> active = currentGeneration.lock();
		if (!active) {
			return true;
		}
		return active->load(std::memory_order_acquire) != generation;
	}
};

class PropertyLoadGuard {
public:
	PropertyLoadGuard() : currentGeneration(std::make_shared<std::atomic<uint64_t>>(0)) {}

	~PropertyLoadGuard() { Invalidate(); }

	PropertyLoadGuard(const PropertyLoadGuard &) = delete;
	PropertyLoadGuard &operator=(const PropertyLoadGuard &) = delete;

	PropertyLoadToken BeginRequest()
	{
		const uint64_t nextGen = currentGeneration->fetch_add(1, std::memory_order_acq_rel) + 1;
		loading = true;
		return PropertyLoadToken{nextGen, currentGeneration};
	}

	bool AcceptResult(const PropertyLoadToken &token)
	{
		if (token.IsStale()) {
			return false;
		}
		loading = false;
		loaded = true;
		return true;
	}

	void Invalidate()
	{
		if (currentGeneration) {
			currentGeneration->fetch_add(1, std::memory_order_acq_rel);
		}
		loading = false;
		loaded = false;
	}

	bool IsLoaded() const { return loaded; }
	bool IsLoading() const { return loading; }
	uint64_t Generation() const
	{
		return currentGeneration ? currentGeneration->load(std::memory_order_acquire) : 0;
	}

private:
	std::shared_ptr<std::atomic<uint64_t>> currentGeneration;
	bool loaded = false;
	bool loading = false;
};

inline QString FormatLazyComboDisplayText(const std::string &cur_id)
{
	if (cur_id.empty()) {
		return QString();
	}

	const size_t firstSep = cur_id.find("\r\n");
	if (firstSep != std::string::npos) {
		const size_t titleStart = firstSep + 2;
		const size_t secondSep = cur_id.find("\r\n", titleStart);
		const std::string title = (secondSep != std::string::npos)
						  ? cur_id.substr(titleStart, secondSep - titleStart)
						  : cur_id.substr(titleStart);
		if (!title.empty()) {
			return QString::fromStdString(title);
		}
	}

	return QString::fromStdString(cur_id);
}

inline void SeedLazyComboBox(QComboBox *combo, const std::string &cur_id, const QString &displayLabel = QString())
{
	if (!combo) {
		return;
	}

	const QString label = displayLabel.isEmpty() ? FormatLazyComboDisplayText(cur_id) : displayLabel;
	combo->blockSignals(true);
	combo->clear();
	combo->addItem(label, QString::fromStdString(cur_id));
	combo->setCurrentIndex(0);
	combo->blockSignals(false);
}

inline bool IsComboActivationKey(int key)
{
	switch (key) {
	case Qt::Key_Space:
	case Qt::Key_F4:
	case Qt::Key_Down:
	case Qt::Key_Up:
	case Qt::Key_PageDown:
	case Qt::Key_PageUp:
	case Qt::Key_Home:
	case Qt::Key_End:
	case Qt::Key_Return:
	case Qt::Key_Enter:
		return true;
	default:
		return false;
	}
}

class LazyComboPopupFilter : public QObject {
public:
	LazyComboPopupFilter(QComboBox *comboBox, std::function<void()> onDemandCallback)
		: QObject(comboBox),
		  comboObj(comboBox),
		  viewObj(comboBox ? comboBox->view() : nullptr),
		  onDemand(std::move(onDemandCallback))
	{
		if (comboBox) {
			comboBox->installEventFilter(this);
			if (QAbstractItemView *view = comboBox->view()) {
				view->installEventFilter(this);
			}
		}
	}

	void TriggerDemand()
	{
		if (inDemand || !onDemand) {
			return;
		}
		inDemand = true;
		onDemand();
		inDemand = false;
	}

protected:
	bool eventFilter(QObject *watched, QEvent *event) override
	{
		if (!comboObj || !event) {
			return QObject::eventFilter(watched, event);
		}

		if (watched == comboObj.data()) {
			switch (event->type()) {
			case QEvent::MouseButtonPress: {
				const auto *mouseEvent = static_cast<QMouseEvent *>(event);
				if (mouseEvent->button() == Qt::LeftButton) {
					TriggerDemand();
				}
				break;
			}
			case QEvent::KeyPress: {
				const auto *keyEvent = static_cast<QKeyEvent *>(event);
				if (IsComboActivationKey(keyEvent->key())) {
					TriggerDemand();
				}
				break;
			}
			case QEvent::Wheel:
				TriggerDemand();
				break;
			default:
				break;
			}
		} else if (watched == viewObj.data() && event->type() == QEvent::Show) {
			TriggerDemand();
		}

		return QObject::eventFilter(watched, event);
	}

private:
	QPointer<QObject> comboObj;
	QPointer<QObject> viewObj;
	std::function<void()> onDemand;
	bool inDemand = false;
};

} // namespace SourceToolbarLazy
