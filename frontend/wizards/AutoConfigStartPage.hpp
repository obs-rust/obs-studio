#pragma once

#include <QWizardPage>

class Ui_AutoConfigStartPage;

class AutoConfigStartPage : public QWizardPage {
	Q_OBJECT

	friend class AutoConfig;

	std::unique_ptr<Ui_AutoConfigStartPage> ui;

public:
	AutoConfigStartPage(QWidget *parent = nullptr);
	~AutoConfigStartPage();

	virtual int nextId() const override;
	bool isComplete() const override;
	bool validatePage() override;
};
