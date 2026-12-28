/* Stand-ins for the widgets that OBSGpuStatusDialog only embeds: the flame
 * graph and the idian group around it. */

#pragma once

#include <QHBoxLayout>
#include <QLabel>
#include <QVBoxLayout>
#include <QWidget>

#include <optional>

class GpuFlameGraphWidget : public QWidget {
public:
	using QWidget::QWidget;
	void SetExpanded(bool) {}
	void SetHostShown(bool) {}
	void SetGpuPassTimersSupported(bool) {}
	void SetExternalGpuPercent(std::optional<double>) {}
};

namespace idian {

class RowInfo : public QLabel {
public:
	RowInfo(QWidget *parent, const QString &title, const QString &) : QLabel(title, parent) {}
};

class Row : public QWidget {
public:
	explicit Row(QWidget *parent) : QWidget(parent), box(new QHBoxLayout(this)) {}
	QHBoxLayout *layout() { return box; }

private:
	QHBoxLayout *box;
};

class RowList : public QWidget {
public:
	explicit RowList(QWidget *parent) : QWidget(parent), box(new QVBoxLayout(this)) {}
	void addRow(QWidget *row) { box->addWidget(row); }

private:
	QVBoxLayout *box;
};

class CollapsibleGroup : public QWidget {
	Q_OBJECT

public:
	explicit CollapsibleGroup(QWidget *parent) : QWidget(parent), rowWidget(new Row(this)), rows(new RowList(this))
	{
	}
	Row *row() { return rowWidget; }
	RowList *list() { return rows; }
	void setExpanded(bool expanded) { emit expandedChanged(expanded); }

signals:
	void expandedChanged(bool expanded);

private:
	Row *rowWidget;
	RowList *rows;
};

} // namespace idian
