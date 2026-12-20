#include "frontend/build/frontend-wizards.pch.hpp"

AutoConfigStartPage::AutoConfigStartPage(QWidget *parent) : QWizardPage(parent), ui(new Ui_AutoConfigStartPage)
{
	AutoConfigPolicy::setupStartForm(*ui, this, OBSBasic::Get()->VCamEnabled());
}

AutoConfigStartPage::~AutoConfigStartPage() {}

bool AutoConfigStartPage::isComplete() const
{
	return AutoConfigPolicy::startUsage(*ui).complete();
}

int AutoConfigStartPage::nextId() const
{
	return AutoConfigPolicy::route(AutoConfigPolicy::startUsage(*ui)).afterStart;
}

bool AutoConfigStartPage::validatePage()
{
	auto *config = qobject_cast<AutoConfig *>(wizard());
	if (!config || !isComplete()) {
		return false;
	}
	config->usage = AutoConfigPolicy::startUsage(*ui);
	return true;
}
