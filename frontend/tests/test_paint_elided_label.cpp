/* A label that is too narrow for its text ends in an ellipsis, and looks as
 * before when the text fits (#7798). Compares what the labels draw. */
#include "../utility/PaintElidedLabel.hpp"

#include <QApplication>
#include <QImage>

#include <cstdio>

namespace {

int failures = 0;

void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

class ElidedLabel : public QLabel {
public:
	using QLabel::QLabel;

protected:
	void paintEvent(QPaintEvent *event) override
	{
		if (!PaintElidedLabel(*this)) {
			QLabel::paintEvent(event);
		}
	}
};

constexpr int HEIGHT = 24;

/* What a label of this width draws. */
QImage drawn(QLabel &label, int width, const QString &style)
{
	label.setStyleSheet(style);
	label.resize(width, HEIGHT);
	label.ensurePolished();
	return label.grab().toImage();
}

QString shortened(const QLabel &label, int width)
{
	return label.fontMetrics().elidedText(label.text(), Qt::ElideRight, width);
}

const QString NAME = QStringLiteral("Sony A6100 on the left desk");
const QString STYLES[] = {QString(), QStringLiteral("color: #ff8000; font-size: 13px;"),
			  QStringLiteral("color: #808080; padding-left: 6px;")};

void test_narrow()
{
	for (const QString &style : STYLES) {
		ElidedLabel label(NAME);
		const QImage image = drawn(label, 80, style);
		/* QLabel's own indent of a label with a frame. */
		const int indent = label.frameWidth() ? label.fontMetrics().horizontalAdvance('x') / 2 : 0;
		const int room = label.contentsRect().width() - indent;

		QLabel expected(shortened(label, room));
		check(expected.text() != NAME && expected.text().endsWith(QChar(0x2026)), "the name does not fit");
		check(image == drawn(expected, 80, style), "a narrow label draws the shortened name");
		check(label.text() == NAME, "the label keeps the full name");
	}
}

void test_wide()
{
	for (const QString &style : STYLES) {
		ElidedLabel label(NAME);
		QLabel plain(NAME);
		check(drawn(label, 400, style) == drawn(plain, 400, style), "a wide label looks as before");
	}
}

/* The widest name that fits is not shortened, one pixel less shortens it. */
void test_limit()
{
	ElidedLabel label(NAME);
	QLabel plain(NAME);
	const int width = label.fontMetrics().horizontalAdvance(NAME);
	check(drawn(label, width, QString()) == drawn(plain, width, QString()), "a name that just fits is whole");
	check(drawn(label, width - 1, QString()) != drawn(plain, width - 1, QString()), "a pixel less shortens it");
}

void test_disabled()
{
	ElidedLabel label(NAME);
	label.setEnabled(false);
	QLabel expected(shortened(label, 80));
	expected.setEnabled(false);
	check(drawn(label, 80, QString()) == drawn(expected, 80, QString()), "a disabled label keeps its color");
}

/* No room at all, no text, and a text that QLabel lays out as HTML. */
void test_left_to_qlabel()
{
	ElidedLabel narrow(NAME);
	drawn(narrow, 0, QString());
	for (const QString &text : {QString(), QStringLiteral("<b>a bold name that is long</b>")}) {
		ElidedLabel label(text);
		QLabel plain(text);
		check(drawn(label, 40, QString()) == drawn(plain, 40, QString()), "QLabel draws this one itself");
	}
}

} // namespace

int main(int argc, char **argv)
{
	qputenv("QT_QPA_PLATFORM", "offscreen");
	QApplication app(argc, argv);

	test_narrow();
	test_wide();
	test_limit();
	test_disabled();
	test_left_to_qlabel();

	std::printf("paint elided label: %d failures\n", failures);
	return failures ? 1 : 0;
}
