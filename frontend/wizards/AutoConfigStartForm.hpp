#pragma once

#include "../utility/AutoConfigPolicy.hpp"
#include "ui_AutoConfigStartPage.h"

namespace AutoConfigPolicy {

// Share the form bindings with the offscreen test without starting OBSBasic.
template<typename Select>
void setupStartForm(Ui_AutoConfigStartPage &ui, QWizardPage *page, bool virtualCamera, Select select)
{
	ui.setupUi(page);
	auto bind = [page, select](QRadioButton *button, QLabel *description, Type type) {
		description->setText(QCoreApplication::translate("AutoConfigStartPage", route(type).description));
		button->setAccessibleDescription(description->text());
		QObject::connect(button, &QRadioButton::clicked, page, [select, type] { select(type); });
	};

	bind(ui.streaming, ui.streamingDescription, Type::Streaming);
	bind(ui.recording, ui.recordingDescription, Type::Recording);
	ui.virtualCam->setVisible(virtualCamera);
	ui.virtualCamDescription->setVisible(virtualCamera);
	if (virtualCamera) {
		bind(ui.virtualCam, ui.virtualCamDescription, Type::VirtualCam);
	}
}

} // namespace AutoConfigPolicy
