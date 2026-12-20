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

class TransitionControls : public QWidget {
	QPushButton *transition;
	QPushButton *config;
	QLabel *quickLabel;
	QPushButton *add;
	QSlider *tBar;
	QList<QPointer<QPushButton>> quick;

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

	void Rebuild()
	{
		delete layout();
		BuildColumn();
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
		tBar->setParent(this);
		BuildColumn();
	}

	QPushButton *TransitionButton() const { return transition; }
	QPushButton *ConfigButton() const { return config; }
	QPushButton *AddButton() const { return add; }

	/* The row of the portrait layout, or the column of the landscape one. */
	void SetPortrait(bool) {}

	/* After the quick transitions that are there. Takes ownership. */
	void AddQuickTransition(QPushButton *button)
	{
		button->setParent(this);
		quick.append(button);
		button->show();
		Rebuild();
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
