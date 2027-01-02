#pragma once

#include "frontend/utility/UiThreadQuestion.hpp"

#include <QDialog>
#include <QMessageBox>
#include <QPushButton>

/* Opens `dialog` as the question of AskOnUiThread() and returns. Its result is
 * the answer. It deletes itself, or its parent does when OBS closes. */
inline void OpenAsQuestion(QDialog *dialog, const UiAnswer &answer)
{
	dialog->setAttribute(Qt::WA_DeleteOnClose);
	dialog->setWindowModality(Qt::ApplicationModal);
	QObject::connect(dialog, &QDialog::finished, dialog, answer);
	dialog->show();
}

/* A message with an OK button, from a worker thread. `parent` runs on the UI thread. */
inline void InformOnUiThread(QObject *context, const std::function<QWidget *()> &parent, const QString &title,
			     const QString &text, const QString &ok)
{
	AskOnUiThread(context, 0, [=](const UiAnswer &answer) {
		auto *box = new QMessageBox(QMessageBox::Information, title, text, QMessageBox::NoButton, parent());
		box->addButton(ok, QMessageBox::AcceptRole);
		OpenAsQuestion(box, answer);
	});
}
