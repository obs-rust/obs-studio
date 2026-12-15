#pragma once

#include <QHash>
#include <QItemSelectionModel>

// Owned and accessed on the model thread. Reuse subscriptions for scenes
// that survive a layout change (including expanded groups).
template<class Item, class Scene, class Subscription> class SourceTreeRoutes {
	struct Entry {
		Scene scene;
		int row;
	};
	QHash<Item, Entry> rows;
	QHash<Scene, Subscription> subscriptions;

public:
	template<class Items, class Parent, class Connect>
	void reset(const Items &items, Parent parent, Connect subscribe)
	{
		QHash<Scene, Subscription> next;
		rows.clear();
		rows.reserve(static_cast<qsizetype>(items.size()));
		int index = 0;
		for (Item item : items) {
			Scene scene = parent(item);
			rows.insert(item, {scene, index++});
			if (scene && !next.contains(scene)) {
				next.insert(scene, subscriptions.contains(scene) ? subscriptions.value(scene)
										 : subscribe(scene));
			}
		}
		subscriptions.swap(next);
	}

	void unsubscribe(Scene scene) { subscriptions.remove(scene); }

	void clear()
	{
		rows.clear();
		subscriptions.clear();
	}

	int row(Item item) const { return rows.value(item, Entry{{}, -1}).row; }

	template<class Deliver> void dispatch(Scene scene, Item item, Deliver deliver) const
	{
		auto it = rows.constFind(item);
		if (it != rows.cend() && it->scene == scene) {
			deliver(it->row);
		}
	}
};

template<class Selected> void restoreSourceSelection(QItemSelectionModel &selection, Selected selected)
{
	const auto *model = selection.model();
	if (!model) {
		return;
	}
	QItemSelection ranges;
	int start = -1;
	const int count = model->rowCount();
	for (int i = 0; i <= count; ++i) {
		if (i < count && selected(i)) {
			if (start < 0) {
				start = i;
			}
		} else if (start >= 0) {
			ranges.select(model->index(start, 0), model->index(i - 1, 0));
			start = -1;
		}
	}
	selection.select(ranges, QItemSelectionModel::ClearAndSelect);
}
