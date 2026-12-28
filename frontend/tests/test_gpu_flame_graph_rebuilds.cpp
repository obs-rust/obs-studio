/* Qt offscreen test of the real GpuFlameGraphWidget (#7456): what a new
 * percentage or snapshot makes Qt do. A collapsed graph must not be rebuilt,
 * and a graph that keeps its height must not lay out the dialog again. */

#include "frontend/components/GpuFlameGraphWidget.cpp.hpp"

#include <QApplication>
#include <QEvent>
#include <QImage>

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

static void checkCount(int got, int want, const char *what)
{
	if (got != want) {
		std::fprintf(stderr, "FAIL: %s: got %d, want %d\n", what, got, want);
		failures++;
	}
}

/* Counts the events of one type that a widget gets. */
class EventCounter : public QObject {
public:
	EventCounter(QWidget *target, QEvent::Type typeIn) : QObject(target), type(typeIn)
	{
		target->installEventFilter(this);
	}
	int Take()
	{
		const int n = count;
		count = 0;
		return n;
	}

protected:
	bool eventFilter(QObject *, QEvent *event) override
	{
		count += event->type() == type;
		return false;
	}

private:
	QEvent::Type type;
	int count = 0;
};

static void settle()
{
	for (int i = 0; i < 5; i++) {
		QApplication::sendPostedEvents();
		QApplication::processEvents();
	}
}

/* The graph in a parent with a layout, as in the inspector dialog. */
struct Host {
	std::string json;
	QWidget window;
	GpuFlameGraphWidget *graph;
	QWidget *canvas;
	EventCounter *layouts;
	EventCounter *paints;

	/* Without `spare` the graph gets all of the height, more than it needs. */
	explicit Host(bool spare = true)
	{
		GpuFlameGraphWidget::Backend backend;
		backend.acquire = [] {
			return 1;
		};
		backend.release = [] {
			return 0;
		};
		backend.fetchTreeJson = [this] {
			return json;
		};
		graph = new GpuFlameGraphWidget(&window, backend);
		auto *box = new QVBoxLayout(&window);
		box->addWidget(graph);
		if (spare) {
			box->addStretch(1);
		}
		canvas = graph->findChild<QWidget *>("gpuFlameGraphCanvas");
		layouts = new EventCounter(&window, QEvent::LayoutRequest);
		paints = new EventCounter(canvas, QEvent::Paint);
		window.resize(700, 900);
		window.show();
		settle();
		layouts->Take();
		paints->Take();
	}
};

/* `depth` nested passes. `ns` changes the times and not the structure. */
static GpuFlameGraphLayout::FlameSnapshot Snapshot(int depth, uint64_t ns)
{
	GpuFlameGraphLayout::PassNode node;
	for (int i = depth; i > 0; i--) {
		GpuFlameGraphLayout::PassNode outer;
		outer.name = "pass " + std::to_string(i);
		outer.kind = "source";
		outer.lane = "graphics_render";
		outer.selfNs = outer.emaSelfNs = ns + static_cast<uint64_t>(i) * 1000;
		outer.totalNs = outer.emaTotalNs = outer.selfNs + node.totalNs;
		if (i < depth) {
			outer.children.push_back(node);
		}
		node = outer;
	}
	GpuFlameGraphLayout::FlameSnapshot snap;
	snap.active = true;
	snap.frameBudgetNs = 16666667;
	snap.totalGpuNs = snap.emaTotalGpuNs = node.totalNs;
	snap.passes.push_back(node);
	return snap;
}

static bool showsAllText(const Host &host, const char *name)
{
	const auto *label = host.graph->findChild<QLabel *>(name);
	return label && label->isVisible() && label->height() >= label->heightForWidth(label->width());
}

/* Only this scale draws the GPU use of other programs. */
static void showFrameBudget(const Host &host)
{
	for (QCheckBox *box : host.graph->findChildren<QCheckBox *>()) {
		if (box->text() == "Show frame budget") {
			box->setChecked(true);
			return;
		}
	}
	check(false, "the graph has a frame budget option");
}

static void collapsedPercentIsKeptForLater()
{
	Host host;
	showFrameBudget(host);
	host.graph->UpdateSnapshot(Snapshot(3, 500000));
	settle();
	host.paints->Take();
	host.layouts->Take();
	for (int i = 1; i <= 20; i++) {
		host.graph->SetExternalGpuPercent(i);
		settle();
	}
	checkCount(host.paints->Take(), 0, "canvas repaints for 20 percentages while collapsed");
	checkCount(host.layouts->Take(), 0, "layout requests for 20 percentages while collapsed");

	/* Expanding shows the last one, as on a graph that was open. */
	host.graph->SetHostShown(true);
	host.graph->SetExpanded(true);
	settle();
	Host open;
	showFrameBudget(open);
	open.graph->SetHostShown(true);
	open.graph->SetExpanded(true);
	open.graph->UpdateSnapshot(Snapshot(3, 500000));
	open.graph->SetExternalGpuPercent(20);
	settle();
	check(host.canvas->grab().toImage() == open.canvas->grab().toImage(),
	      "expanding shows the percentage that came while collapsed");

	const QImage at20 = open.canvas->grab().toImage();
	open.paints->Take();
	open.graph->SetExternalGpuPercent(20);
	settle();
	checkCount(open.paints->Take(), 0, "canvas repaints for an unchanged percentage");
	open.graph->SetExternalGpuPercent(40);
	settle();
	check(open.paints->Take() > 0, "a new percentage repaints an open graph");
	check(open.canvas->grab().toImage() != at20, "a new percentage changes the picture");
}

static void steadyHeightKeepsTheLayout(bool spare)
{
	Host host(spare);
	host.graph->SetHostShown(true);
	host.graph->SetExpanded(true);
	host.graph->UpdateSnapshot(Snapshot(4, 500000));
	settle();
	host.layouts->Take();
	host.paints->Take();
	const QString before = host.graph->findChild<QLabel *>("gpuFlameGraphTopPasses")->text();
	for (uint64_t i = 1; i <= 100; i++) {
		host.graph->UpdateSnapshot(Snapshot(4, 500000 + i * 1000));
		settle();
	}
	checkCount(host.layouts->Take(), 0, "layout requests for 100 snapshots of one height");
	check(host.paints->Take() >= 100, "every snapshot repaints the canvas");
	check(host.graph->findChild<QLabel *>("gpuFlameGraphTopPasses")->text() != before,
	      "the top passes show the new times");
}

static void changedHeightLaysOutAgain()
{
	Host host;
	host.graph->SetHostShown(true);
	host.graph->SetExpanded(true);
	host.graph->UpdateSnapshot(Snapshot(1, 500000));
	settle();
	const int canvasBefore = host.canvas->height();
	const int hintBefore = host.window.sizeHint().height();
	host.layouts->Take();
	host.graph->UpdateSnapshot(Snapshot(12, 500000));
	settle();
	check(host.layouts->Take() > 0, "a taller graph lays out the parent");
	check(host.canvas->height() > canvasBefore, "the canvas grows with the graph");
	check(host.window.sizeHint().height() > hintBefore, "the parent makes room for a taller graph");
	check(showsAllText(host, "gpuFlameGraphTopPasses"), "more top passes are not cut off");
	check(showsAllText(host, "gpuFlameGraphHeadline"), "the headline is not cut off");

	host.window.resize(host.window.minimumSizeHint().width(), 1200);
	settle();
	check(showsAllText(host, "gpuFlameGraphTopPasses"), "top passes wrap in a narrow window");
	check(showsAllText(host, "gpuFlameGraphHeadline"), "the headline wraps in a narrow window");

	host.window.resize(700, 1600);
	host.window.setStyleSheet("QLabel { font-size: 24px; }");
	settle();
	check(showsAllText(host, "gpuFlameGraphTopPasses"), "top passes fit after a theme change");
	check(showsAllText(host, "gpuFlameGraphHeadline"), "the headline fits after a theme change");

	host.graph->UpdateSnapshot({});
	settle();
	check(!host.graph->findChild<QLabel *>("gpuFlameGraphTopPasses")->isVisible(), "no passes, no list");
	check(!host.graph->findChild<QLabel *>("gpuFlameGraphHeadline")->isVisible(), "no passes, no headline");
}

static void equalPollIsSkipped()
{
	Host host;
	host.json = R"({"active":true,"frame_index":7,"frame_budget_ns":16666667,"passes":[)"
		    R"({"name":"a","kind":"source","total_ns":900000,"self_ns":900000,)"
		    R"("ema_total_ns":900000,"ema_self_ns":900000}]})";
	host.graph->SetHostShown(true);
	host.graph->SetExpanded(true);
	settle();
	check(showsAllText(host, "gpuFlameGraphTopPasses"), "the poll fills the graph");
	host.paints->Take();
	for (int i = 0; i < 5; i++) {
		QMetaObject::invokeMethod(host.graph, "OnPollTick");
		settle();
	}
	checkCount(host.paints->Take(), 0, "canvas repaints for 5 equal polls");
}

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	collapsedPercentIsKeptForLater();
	steadyHeightKeepsTheLayout(true);
	steadyHeightKeepsTheLayout(false);
	changedHeightLaysOutAgain();
	equalPollIsSkipped();

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_gpu_flame_graph_rebuilds: ok");
	return 0;
}
