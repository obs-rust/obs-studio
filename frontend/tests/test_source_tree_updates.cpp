#include "../components/SourceTreeUpdates.hpp"
#include "../../shared/qt/idian/include/Idian/TintedPixmap.hpp"

#include <QApplication>
#include <QPixmapCache>
#include <QStandardItemModel>
#include <cstdlib>

#define CHECK(condition)                                         \
	do {                                                     \
		if (!(condition))                                \
			qFatal("Failed: " #condition);           \
	} while (false)

#include "instance_activation.hpp"

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);
	const int client = activationClient(app.arguments());
	if (client >= 0) {
		return client;
	}
	testInstanceActivation();
	testActivationSocketPlace();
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

		// Reparent without moving the row, then unsubscribe on scene removal and collapse.
		routes.reset(items, [](int) { return 2; }, connectScene);
		CHECK(subscriptions == 2);
		routes.dispatch(1, 0, [](int) { qFatal("old parent"); });
		routes.dispatch(2, 0, [&](int row) {
			CHECK(row == 1);
			++deliveries;
		});
		CHECK(deliveries == count + 2);

		routes.unsubscribe(2);
		routes.reset(items, [](int) { return 2; }, connectScene);
		CHECK(subscriptions == 3);

		items.clear();
		routes.reset(items, scene, connectScene);
		CHECK(routes.row(0) == -1);
		routes.dispatch(2, 0, [](int) { qFatal("collapsed group"); });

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
		// Clearing an already-empty selection emits no extra notification.
		restoreSourceSelection(selection, [](int) { return false; });
		CHECK(changes == 2 && !selection.hasSelection());
	}

	// Null pixmap is a safe no-op.
	CHECK(idian::tintedPixmap(QPixmap(), Qt::red).isNull());

	QImage baseImg(16, 16, QImage::Format_ARGB32_Premultiplied);
	baseImg.fill(Qt::white);
	baseImg.setPixelColor(15, 15, Qt::transparent);
	baseImg.setDevicePixelRatio(2);
	QPixmap source = QPixmap::fromImage(baseImg);
	auto red = idian::tintedPixmap(source, Qt::red);
	CHECK(red.cacheKey() == idian::tintedPixmap(source, Qt::red).cacheKey());
	CHECK(red.devicePixelRatio() == 2);
	CHECK(red.toImage().pixelColor(0, 0) == QColor(Qt::red));
	CHECK(red.toImage().pixelColor(15, 15).alpha() == 0);
	CHECK(idian::tintedPixmap(source, Qt::blue).toImage().pixelColor(0, 0) == QColor(Qt::blue));
	QColor translucent(255, 0, 0, 128);
	CHECK(idian::tintedPixmap(source, translucent).toImage().pixelColor(0, 0) == translucent);

	// Cache eviction / theme flush recomputes cleanly.
	QPixmapCache::clear();
	auto redAfterClear = idian::tintedPixmap(source, Qt::red);
	CHECK(redAfterClear.cacheKey() != red.cacheKey());
	CHECK(redAfterClear.toImage().pixelColor(0, 0) == QColor(Qt::red));

	// Mutating the source pixmap invalidates the cache key.
	source.fill(Qt::transparent);
	CHECK(idian::tintedPixmap(source, Qt::red).toImage().pixelColor(0, 0).alpha() == 0);
}
