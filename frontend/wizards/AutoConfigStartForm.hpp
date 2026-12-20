#pragma once

#include "../utility/AutoConfigPolicy.hpp"
#include "ui_AutoConfigStartPage.h"

#include <QSignalBlocker>

namespace AutoConfigPolicy {

inline Usage startUsage(const Ui_AutoConfigStartPage &ui)
{
	return {ui.streaming->isChecked(), ui.recording->isChecked(), ui.virtualCam->isChecked()};
}

// Share the form bindings with the offscreen test without starting OBSBasic.
inline void setupStartForm(Ui_AutoConfigStartPage &ui, QWizardPage *page, bool virtualCamera)
{
	ui.setupUi(page);
	const auto bind = [](QCheckBox *button, QLabel *description, const char *key) {
		description->setText(QCoreApplication::translate("AutoConfigStartPage", key));
		button->setAccessibleDescription(description->text());
	};
	bind(ui.streaming, ui.streamingDescription, "Basic.AutoConfig.StartPage.WillStream.Description");
	bind(ui.recording, ui.recordingDescription, "Basic.AutoConfig.StartPage.WillRecord.Description");
	bind(ui.virtualCam, ui.virtualCamDescription, "Basic.AutoConfig.StartPage.VirtualCam.Description");
	ui.virtualCam->setVisible(virtualCamera);
	ui.virtualCamDescription->setVisible(virtualCamera);

	QObject::connect(ui.streaming, &QCheckBox::toggled, page, &QWizardPage::completeChanged);
	QObject::connect(ui.recording, &QCheckBox::toggled, page, &QWizardPage::completeChanged);
	QObject::connect(ui.virtualCam, &QCheckBox::toggled, page, [&ui, page, prior = Usage{}](bool checked) mutable {
		const QSignalBlocker blockStream(ui.streaming);
		const QSignalBlocker blockRecord(ui.recording);
		if (checked) {
			prior = startUsage(ui);
		}
		ui.streaming->setChecked(!checked && prior.stream);
		ui.recording->setChecked(!checked && prior.record);
		ui.streaming->setEnabled(!checked);
		ui.recording->setEnabled(!checked);
		emit page->completeChanged();
	});
}

} // namespace AutoConfigPolicy
