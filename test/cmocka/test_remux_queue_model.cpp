/* Tools > Remux: the queue model behind the remux dialog's table.
 *
 * beginProcessing() and endProcessing() hide and show the empty insertion row
 * at the end of the queue. They sent rowsRemoved/rowsInserted while
 * rowCount() still gave the old count, so a view or proxy saw a row count
 * that disagreed with the notification. Their dataChanged and the one from
 * checkInputPath() also ended one past the last row or column, so the
 * bottom-right index was invalid (and with an empty queue, the top-left too).
 *
 * Two inputs that differ only in extension (capture.flv, capture.mkv) both
 * get the target capture.mp4. checkForOverwrites() only lists targets that
 * already exist, so the batch ran with no warning and the second result
 * replaced the first (upstream obsproject/obs-studio#14297, #6137).
 * checkForDuplicateTargets() lists them so the dialog can stop first.
 *
 * Builds the real utility/RemuxQueueModel.cpp and checks every notification
 * against rowCount()/columnCount(). Qt's offscreen platform, no display. */

#include <QApplication>
#include <QDir>
#include <QFile>
#include <QTemporaryDir>
#include <QLibraryInfo>
#include <QModelIndex>
#include "frontend/utility/RemuxQueueModel.hpp"

#include <stdarg.h>
#include <stdio.h>
#include <stddef.h>
#include <setjmp.h>
#include <stdint.h>
extern "C" {
#include <cmocka.h>
}

namespace {

/* Records whether every notification the model sends is consistent. */
struct Watcher {
	RemuxQueueModel &model;
	int badDataChanged = 0;
	int dataChanged = 0;
	int rowsRemovedCount = -1;
	int rowsInsertedCount = -1;
	int aboutToRemoveCount = -1;
	int aboutToInsertCount = -1;

	explicit Watcher(RemuxQueueModel &m) : model(m)
	{
		QObject::connect(&model, &QAbstractItemModel::dataChanged,
				 [this](const QModelIndex &tl, const QModelIndex &br) {
					 dataChanged++;
					 if (!tl.isValid() || !br.isValid() || tl.row() > br.row() ||
					     tl.column() > br.column() || br.row() >= model.rowCount() ||
					     br.column() >= model.columnCount()) {
						 badDataChanged++;
					 }
				 });
		QObject::connect(&model, &QAbstractItemModel::rowsAboutToBeRemoved,
				 [this](const QModelIndex &, int, int) { aboutToRemoveCount = model.rowCount(); });
		QObject::connect(&model, &QAbstractItemModel::rowsAboutToBeInserted,
				 [this](const QModelIndex &, int, int) { aboutToInsertCount = model.rowCount(); });
		QObject::connect(&model, &QAbstractItemModel::rowsRemoved,
				 [this](const QModelIndex &, int, int) { rowsRemovedCount = model.rowCount(); });
		QObject::connect(&model, &QAbstractItemModel::rowsInserted,
				 [this](const QModelIndex &, int, int) { rowsInsertedCount = model.rowCount(); });
	}
};

void addEntry(RemuxQueueModel &model, const char *path)
{
	int row = model.rowCount() - 1; /* the insertion row */
	assert_true(model.setData(model.index(row, RemuxEntryColumn::InputPath), QString(path), Qt::EditRole));
}

/* An empty file at dir/name, so the entry for it is Ready. */
QString touch(const QTemporaryDir &dir, const char *name)
{
	const QString path = dir.filePath(QString::fromUtf8(name));
	QFile file(path);
	assert_true(file.open(QIODevice::WriteOnly));
	file.close();
	return path;
}

/* Targets don't exist, so compare paths, not QFileInfo (equal when both are missing). */
bool samePath(const QString &a, const QString &b)
{
	return QDir::cleanPath(QDir::fromNativeSeparators(a)) == QDir::cleanPath(QDir::fromNativeSeparators(b));
}

void addEntry(RemuxQueueModel &model, const QString &path)
{
	addEntry(model, path.toUtf8().constData());
}

} // namespace

/* Editing an input path reports the changed row's cells, all of them valid. */
static void input_path_change_range_is_valid(void **)
{
	RemuxQueueModel model;
	addEntry(model, "/nonexistent/a.flv");
	Watcher w(model);

	assert_true(model.setData(model.index(0, RemuxEntryColumn::InputPath), QString("/nonexistent/b.mkv"),
				  Qt::EditRole));
	assert_int_equal(w.dataChanged, 1);
	assert_int_equal(w.badDataChanged, 0);
}

/* Starting: rowCount() still has the insertion row when rowsAboutToBeRemoved
 * arrives and already lacks the insertion row when rowsRemoved
 * arrives, and the state column update covers only real rows. */
static void begin_processing_notifies_consistently(void **)
{
	RemuxQueueModel model;
	addEntry(model, "/nonexistent/a.flv");
	addEntry(model, "/nonexistent/b.flv");
	assert_int_equal(model.rowCount(), 3);
	Watcher w(model);

	model.beginProcessing();
	assert_int_equal(model.rowCount(), 2);
	assert_int_equal(w.aboutToRemoveCount, 3);
	assert_int_equal(w.rowsRemovedCount, 2);
	assert_int_equal(w.badDataChanged, 0);
}

/* Finishing: rowCount() still lacks the insertion row when
 * rowsAboutToBeInserted arrives and already has the insertion row back when
 * rowsInserted arrives, and the state column update stays in range. */
static void end_processing_notifies_consistently(void **)
{
	RemuxQueueModel model;
	addEntry(model, "/nonexistent/a.flv");
	model.beginProcessing();
	Watcher w(model);

	model.endProcessing();
	assert_int_equal(model.rowCount(), 2);
	assert_int_equal(w.aboutToInsertCount, 1);
	assert_int_equal(w.rowsInsertedCount, 2);
	assert_int_equal(w.badDataChanged, 0);
}

/* An empty queue has no real rows to update: no invalid range is sent. */
static void empty_queue_sends_no_invalid_range(void **)
{
	RemuxQueueModel model;
	Watcher w(model);

	model.beginProcessing();
	assert_int_equal(w.rowsRemovedCount, 0);
	model.endProcessing();
	assert_int_equal(w.rowsInsertedCount, 1);
	assert_int_equal(w.badDataChanged, 0);
}

/* capture.flv and capture.mkv both target capture.mp4, which doesn't exist
 * yet: the overwrite check is silent, the duplicate check names it once. */
static void shared_basename_target_is_reported(void **)
{
	QTemporaryDir dir;
	assert_true(dir.isValid());
	RemuxQueueModel model;
	addEntry(model, touch(dir, "capture.flv"));
	addEntry(model, touch(dir, "capture.mkv"));

	assert_true(model.checkForOverwrites().isEmpty());
	const QStringList duplicates = model.checkForDuplicateTargets();
	assert_int_equal(duplicates.size(), 1);
	assert_true(samePath(duplicates.first(), dir.filePath("capture.mp4")));
}

/* Three entries on one target still name it once; a distinct one isn't named. */
static void shared_target_is_reported_once(void **)
{
	QTemporaryDir dir;
	assert_true(dir.isValid());
	RemuxQueueModel model;
	addEntry(model, touch(dir, "capture.flv"));
	addEntry(model, touch(dir, "capture.mkv"));
	addEntry(model, touch(dir, "capture.ts"));
	addEntry(model, touch(dir, "other.mkv"));

	const QStringList duplicates = model.checkForDuplicateTargets();
	assert_int_equal(duplicates.size(), 1);
	assert_true(samePath(duplicates.first(), dir.filePath("capture.mp4")));
}

/* Distinct targets, and entries that aren't ready, are not duplicates. */
static void distinct_or_invalid_targets_are_not_reported(void **)
{
	QTemporaryDir dir;
	assert_true(dir.isValid());
	RemuxQueueModel model;
	addEntry(model, touch(dir, "a.flv"));
	addEntry(model, touch(dir, "b.flv"));
	addEntry(model, dir.filePath("missing.mkv")); /* InvalidPath, no target */
	addEntry(model, dir.filePath("missing.flv"));

	assert_true(model.checkForDuplicateTargets().isEmpty());
}

#ifdef _WIN32
/* With no platform plugin, a release Qt on Windows shows a modal message box
 * before it exits when the process has no console window, and under ctest on
 * a CI runner nobody closes it. Look for the plugin where Qt does
 * (QT_QPA_PLATFORM_PLUGIN_PATH, then <library path>/platforms) and fail on
 * stderr instead. Same check as test_top_level_windows. */
static bool platform_plugin_found(const char *name)
{
	const QString file =
		QStringLiteral("q%1%2.dll")
			.arg(QString::fromLatin1(name), QLibraryInfo::isDebugBuild() ? QStringLiteral("d") : QString());
	QStringList dirs;
	const QString plugin_path = qEnvironmentVariable("QT_QPA_PLATFORM_PLUGIN_PATH");
	if (!plugin_path.isEmpty()) {
		dirs.append(plugin_path);
	}
	for (const QString &dir : QCoreApplication::libraryPaths()) {
		dirs.append(dir + QStringLiteral("/platforms"));
	}
	for (const QString &dir : dirs) {
		if (QDir(dir).exists(file)) {
			return true;
		}
	}
	fprintf(stderr, "Qt platform plugin %s not found; looked in:\n", qPrintable(file));
	for (const QString &dir : dirs) {
		fprintf(stderr, "  %s\n", qPrintable(QDir::toNativeSeparators(dir)));
	}
	return false;
}
#endif

int main(int argc, char **argv)
{
#ifdef _WIN32
	/* The Windows Qt from obs-deps ships no qoffscreen.dll (no FreeType). */
	qputenv("QT_QPA_PLATFORM", "minimal");
	if (!platform_plugin_found("minimal")) {
		return 1;
	}
#else
	qputenv("QT_QPA_PLATFORM", "offscreen");
#endif
	QApplication app(argc, argv);

	const struct CMUnitTest tests[] = {
		cmocka_unit_test(input_path_change_range_is_valid),
		cmocka_unit_test(begin_processing_notifies_consistently),
		cmocka_unit_test(end_processing_notifies_consistently),
		cmocka_unit_test(empty_queue_sends_no_invalid_range),
		cmocka_unit_test(shared_basename_target_is_reported),
		cmocka_unit_test(shared_target_is_reported_once),
		cmocka_unit_test(distinct_or_invalid_targets_are_not_reported),
	};
	return cmocka_run_group_tests(tests, NULL, NULL);
}
