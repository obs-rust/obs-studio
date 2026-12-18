#include "frontend/build/frontend-wizards.pch.hpp"

#define wiz reinterpret_cast<AutoConfig *>(wizard())

AutoConfigStartPage::AutoConfigStartPage(QWidget *parent) : QWizardPage(parent), ui(new Ui_AutoConfigStartPage)
{
	AutoConfigPolicy::setupStartForm(*ui, this, OBSBasic::Get()->VCamEnabled(),
					 [this](AutoConfig::Type type) { wiz->type = type; });
}

AutoConfigStartPage::~AutoConfigStartPage() {}

int AutoConfigStartPage::nextId() const
{
	return AutoConfigPolicy::route(wiz->type).afterStart;
}

/* File-local macros (BUILD.md): out of the next file in the unity group. */
#undef wiz
