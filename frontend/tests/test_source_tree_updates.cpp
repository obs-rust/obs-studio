#include "../components/SourceTreeUpdates.hpp"
#include "../../shared/qt/idian/include/Idian/TintedPixmap.hpp"

#include <QApplication>
#include <QStandardItemModel>
#include <cstdlib>

#define CHECK(condition) do { if (!(condition)) qFatal("Failed: " #condition); } while (false)

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	for (int count : {50, 200}) {
		SourceTreeRoutes<int, int, int> routes;
		int subscriptions = 0;
		auto connectScene = [&](int) {
			return ++subscriptions;
		};
		auto scene = [count](int item) {
			return item < count ? 1 : 2;
		};
		QList<int> items;
		for (int i = 0; i < count; ++i) {
			items.append(i);
		}
		routes.reset(items, scene, connectScene);
		CHECK(subscriptions == 1);
		int deliveries = 0;
		for (int i : items) {
			routes.dispatch(1, i, [&](int row) {
				CHECK(row == i);
				++deliveries;
			});
		}
		CHECK(deliveries == count);
		items.prepend(count);
		items.removeLast();
		routes.reset(items, scene, connectScene);
		CHECK(subscriptions == 2);
		CHECK(routes.row(0) == 1);
		routes.dispatch(1, count, [](int) { qFatal("wrong scene"); });
		routes.dispatch(1, count - 1, [](int) { qFatal("removed row"); });
		routes.dispatch(2, count, [&](int row) {
			CHECK(row == 0);
			++deliveries;
		});
		CHECK(deliveries == count + 1);

		QStandardItemModel model(count, 1);
		QItemSelectionModel selection(&model);
		int changes = 0;
		QObject::connect(&selection, &QItemSelectionModel::selectionChanged, [&] { ++changes; });
		auto selected = [](int row) {
			return row % 3 != 2;
		};
		restoreSourceSelection(selection, selected);
		CHECK(changes == 1);
		for (int i = 0; i < count; ++i) {
			CHECK(selection.isSelected(model.index(i, 0)) == selected(i));
		}
		restoreSourceSelection(selection, [](int) { return false; });
		CHECK(changes == 2 && !selection.hasSelection());
	}

	QPixmap source(16, 16);
	source.fill(Qt::white);
	source.setDevicePixelRatio(2);
	auto red = idian::tintedPixmap(source, Qt::red);
	CHECK(red.cacheKey() == idian::tintedPixmap(source, Qt::red).cacheKey());
	CHECK(red.devicePixelRatio() == 2);
	CHECK(red.toImage().pixelColor(0, 0) == QColor(Qt::red));
	CHECK(idian::tintedPixmap(source, Qt::blue).toImage().pixelColor(0, 0) == QColor(Qt::blue));
	source.fill(Qt::transparent);
	CHECK(idian::tintedPixmap(source, Qt::red).toImage().pixelColor(0, 0).alpha() == 0);
}
