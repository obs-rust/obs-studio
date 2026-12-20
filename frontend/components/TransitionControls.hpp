#pragma once

/* The Studio Mode transition controls: Transition button and its menu, the
 * quick transitions, their add button and the T-bar. Depends on Qt Widgets
 * only, so frontend/tests/test_transition_controls.cpp runs it alone. */

#include <QBoxLayout>
#include <QLabel>
#include <QLayout>
#include <QList>
#include <QPointer>
#include <QPushButton>
#include <QSlider>
#include <QWidget>

/* One row, centered. An item that does not fit starts a new line. The last
 * item (the T-bar) takes the space that is left on its line, up to its
 * maximum width. */
class TransitionRowLayout : public QLayout {
	QList<QLayoutItem *> items;

	/* How much wider than its size hint the last item can be. */
	int LastGrowth() const
	{
		if (items.isEmpty()) {
			return 0;
		}
		const int maximum = items.last()->maximumSize().width();
		return maximum < QWIDGETSIZE_MAX ? qMax(0, maximum - items.last()->sizeHint().width()) : 0;
	}

	int Arrange(const QRect &rect, bool apply) const
	{
		int y = rect.y();
		qsizetype first = 0;

		while (first < items.size()) {
			int width = items[first]->sizeHint().width();
			int height = items[first]->sizeHint().height();
			qsizetype end = first + 1;
			for (; end < items.size(); end++) {
				const QSize hint = items[end]->sizeHint();
				if (width + spacing() + hint.width() > rect.width()) {
					break;
				}
				width += spacing() + hint.width();
				height = qMax(height, hint.height());
			}

			int grow = 0;
			if (end == items.size()) {
				grow = qBound(0, rect.width() - width, LastGrowth());
			}

			int x = rect.x() + qMax(0, (rect.width() - width - grow) / 2);
			for (; first < end; first++) {
				QSize size = items[first]->sizeHint();
				if (first == items.size() - 1) {
					size.rwidth() += grow;
				}
				size.setWidth(qMin(size.width(), rect.width()));
				if (apply) {
					const int top = y + (height - size.height()) / 2;
					items[first]->setGeometry(QRect(QPoint(x, top), size));
				}
				x += size.width() + spacing();
			}
			y += height + (end < items.size() ? spacing() : 0);
		}
		return y - rect.y();
	}

public:
	~TransitionRowLayout() override { qDeleteAll(items); }

	void addItem(QLayoutItem *item) override { items.append(item); }
	int count() const override { return static_cast<int>(items.size()); }
	QLayoutItem *itemAt(int index) const override { return items.value(index); }
	QLayoutItem *takeAt(int index) override
	{
		return index >= 0 && index < items.size() ? items.takeAt(index) : nullptr;
	}

	bool hasHeightForWidth() const override { return true; }
	int heightForWidth(int width) const override
	{
		const QMargins m = contentsMargins();
		return Arrange(QRect(0, 0, width - m.left() - m.right(), 0), false) + m.top() + m.bottom();
	}
	void setGeometry(const QRect &rect) override
	{
		QLayout::setGeometry(rect);
		Arrange(rect.marginsRemoved(contentsMargins()), true);
	}
	QSize sizeHint() const override
	{
		int width = LastGrowth() + spacing() * static_cast<int>(qMax(qsizetype(0), items.size() - 1));
		int height = 0;
		for (const QLayoutItem *item : items) {
			const QSize hint = item->sizeHint();
			width += hint.width();
			height = qMax(height, hint.height());
		}
		return QSize(width, height).grownBy(contentsMargins());
	}
	QSize minimumSize() const override
	{
		QSize size;
		for (const QLayoutItem *item : items) {
			size = size.expandedTo(item->sizeHint());
		}
		return size.grownBy(contentsMargins());
	}
};

class TransitionControls : public QWidget {
	QPushButton *transition;
	QPushButton *config;
	QLabel *quickLabel;
	QPushButton *add;
	QSlider *tBar;
	QList<QPointer<QPushButton>> quick;
	bool portrait = false;

	static constexpr int ROW_T_BAR_WIDTH = 300;

	void BuildColumn()
	{
		QVBoxLayout *column = new QVBoxLayout();
		column->setSpacing(4);

		QHBoxLayout *main = new QHBoxLayout();
		main->setSpacing(2);
		main->addWidget(transition);
		main->addWidget(config);

		QHBoxLayout *quickHeader = new QHBoxLayout();
		quickHeader->setSpacing(2);
		quickHeader->addWidget(quickLabel);
		quickHeader->addWidget(add);

		column->addStretch(0);
		column->addLayout(main);
		column->addLayout(quickHeader);
		for (const QPointer<QPushButton> &button : quick) {
			if (button) {
				column->addWidget(button);
			}
		}
		column->addWidget(tBar);
		column->addStretch(0);
		setLayout(column);
	}

	void BuildRow()
	{
		TransitionRowLayout *row = new TransitionRowLayout();
		row->setSpacing(4);
		row->setContentsMargins(4, 4, 4, 4);
		row->addWidget(transition);
		row->addWidget(config);
		for (const QPointer<QPushButton> &button : quick) {
			if (button) {
				row->addWidget(button);
			}
		}
		row->addWidget(add);
		row->addWidget(tBar);
		setLayout(row);
	}

	void Rebuild()
	{
		quick.removeIf([](const QPointer<QPushButton> &button) { return !button; });
		delete layout();
		quickLabel->setVisible(!portrait);
		tBar->setMaximumWidth(portrait ? ROW_T_BAR_WIDTH : QWIDGETSIZE_MAX);
		if (portrait) {
			BuildRow();
		} else {
			BuildColumn();
		}
	}

public:
	/* Takes ownership of the T-bar. */
	TransitionControls(const QString &transitionText, const QString &quickText, QSlider *tBar_,
			   QWidget *parent = nullptr)
		: QWidget(parent),
		  transition(new QPushButton(transitionText, this)),
		  config(new QPushButton(this)),
		  quickLabel(new QLabel(quickText, this)),
		  add(new QPushButton(this)),
		  tBar(tBar_)
	{
		transition->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
		config->setProperty("class", "icon-dots-vert");
		quickLabel->setSizePolicy(QSizePolicy::Expanding, QSizePolicy::Preferred);
		add->setProperty("class", "icon-plus");
		add->setToolTip(quickText);
		tBar->setParent(this);
		Rebuild();
	}

	QPushButton *TransitionButton() const { return transition; }
	QPushButton *ConfigButton() const { return config; }
	QPushButton *AddButton() const { return add; }

	/* The row of the portrait layout, or the column of the landscape one. */
	void SetPortrait(bool portrait_)
	{
		if (portrait != portrait_) {
			portrait = portrait_;
			Rebuild();
		}
	}

	/* After the quick transitions that are there. Takes ownership. */
	void AddQuickTransition(QPushButton *button)
	{
		button->setParent(this);
		quick.append(button);
		button->show();
		Rebuild();
	}

	void ClearQuickTransitions()
	{
		for (const QPointer<QPushButton> &button : quick) {
			delete button.data();
		}
		quick.clear();
	}

	void SetQuickTransitionsEnabled(bool enabled)
	{
		for (const QPointer<QPushButton> &button : quick) {
			if (button) {
				button->setEnabled(enabled);
			}
		}
	}
};
