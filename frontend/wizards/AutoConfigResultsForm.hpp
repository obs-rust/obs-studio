#pragma once

#include "../utility/AutoConfigPolicy.hpp"
#include "ui_AutoConfigTestPage.h"

#include <QFormLayout>

namespace AutoConfigResultsForm {

inline QString translate(const char *key)
{
	return QCoreApplication::translate("AutoConfigTestPage", key);
}

inline QLabel *addChange(QFormLayout &form, const char *label, const QString &current, const QString &next)
{
	auto *value = new QLabel(translate("Basic.AutoConfig.TestPage.Result.Change").arg(current, next));
	value->setTextFormat(Qt::PlainText);
	value->setWordWrap(true);
	form.addRow(translate(label), value);
	return value;
}

inline void showOutputMode(Ui_AutoConfigTestPage &ui, QFormLayout &form, AutoConfigPolicy::OutputMode mode,
			   const QString &current, bool configureOutput = true)
{
	using namespace AutoConfigPolicy;
	const bool advanced = configureOutput && mode == OutputMode::Advanced;
	ui.switchOutputMode->setChecked(false);
	ui.switchOutputMode->setVisible(advanced);
	ui.advancedOutputNotice->setVisible(advanced);
	ui.switchOutputMode->setAccessibleDescription(ui.advancedOutputNotice->text());
	if (!configureOutput || mode == OutputMode::Simple) {
		return;
	}

	auto *row =
		addChange(form, "Basic.Settings.Output.Mode", current, translate("Basic.Settings.Output.Mode.Simple"));
	auto update = [&form, mode, row](bool checked) {
		form.setRowVisible(row, changesOutputMode(mode, checked));
	};
	QObject::connect(ui.switchOutputMode, &QCheckBox::toggled, &form, update);
	update(false);
}

inline void showRecordingProbeResult(QFormLayout &form, AutoConfigPolicy::RecordingPlan recording)
{
	if (recording.probeFailed) {
		auto *notice = new QLabel(translate("Basic.AutoConfig.TestPage.Result.RecordingProbeFailed"));
		notice->setWordWrap(true);
		form.addRow(notice);
	}
}

} // namespace AutoConfigResultsForm
