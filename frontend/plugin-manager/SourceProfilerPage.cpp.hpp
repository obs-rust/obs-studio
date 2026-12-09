#include "frontend/build/frontend-plugin-manager-sourceprofilerpage.pch.hpp"

namespace {

enum Column {
	ColumnName,
	ColumnRenderAvg,
	ColumnRenderMax,
	ColumnGpuAvg,
	ColumnGpuMemory,
	ColumnQueueMax,
	ColumnDropped,
	ColumnAudioMax,
	ColumnAudioIssues,
	ColumnAudioFilter,
	ColumnEncode,
	ColumnOutput,
	ColumnSettings,
	ColumnTickAvg,
	ColumnLate,
	ColumnCount
};

/* A proc of docs/source-profiler.md with an "out string json". */
std::string ProfilerJson(const char *proc)
{
	std::string out;
	calldata_t cd = {};
	const char *json = nullptr;
	if (proc_handler_call(obs_get_proc_handler(), proc, &cd) && calldata_get_string(&cd, "json", &json) && json) {
		out = json;
	}
	calldata_free(&cd);
	return out;
}

/* The audio queue (#5996): the most audio buffered, and the buffering
 * added, the audio dropped and the restarts; a row without audio shows a
 * dash. A source row's tooltip has the average buffered audio. */
void SetAudio(QTreeWidgetItem *item, const std::optional<SourceProfilerAudio> &audio, bool sourceRow)
{
	const QString dash = QString::fromUtf8("\u2013");
	if (!audio) {
		item->setText(ColumnAudioMax, dash);
		item->setText(ColumnAudioIssues, dash);
		return;
	}
	item->setText(ColumnAudioMax, QString::fromStdString(SourceProfilerMsText(audio->queuedMaxNs)));
	item->setText(ColumnAudioIssues, QTStr("PluginManager.Performance.AudioIssues")
						 .arg(QString::fromStdString(SourceProfilerMsText(audio->bufferingNs)),
						      QString::fromStdString(SourceProfilerMsText(audio->droppedNs)),
						      QLocale().toString(static_cast<qulonglong>(audio->restarts))));
	if (sourceRow) {
		item->setToolTip(ColumnAudioMax,
				 QTStr("PluginManager.Performance.AudioMax.SourceToolTip")
					 .arg(QString::fromStdString(SourceProfilerMsText(audio->queuedAvgNs))));
	}
}

/* The audio filter time (#6015): per frame, with the slowest call and the
 * calls in the tooltip; a row without an audio filter shows a dash. */
void SetAudioFilter(QTreeWidgetItem *item, const std::optional<SourceProfilerAudioFilter> &filter)
{
	if (!filter) {
		item->setText(ColumnAudioFilter, QString::fromUtf8("\u2013"));
		return;
	}
	item->setText(ColumnAudioFilter, QString::fromStdString(SourceProfilerMsText(filter->ns)));
	item->setToolTip(ColumnAudioFilter, QTStr("PluginManager.Performance.AudioFilter.ToolTip")
						    .arg(QString::fromStdString(SourceProfilerMsText(filter->maxNs)),
							 QLocale().toString(static_cast<qulonglong>(filter->calls))));
}

/* The encode time (#6046): per frame, with the slowest call and the calls
 * in the tooltip; a row without encoders shows a dash. */
void SetCalls(QTreeWidgetItem *item, int column, const std::optional<SourceProfilerEncode> &calls)
{
	if (!calls) {
		item->setText(column, QString::fromUtf8("\u2013"));
		return;
	}
	item->setText(column, QString::fromStdString(SourceProfilerMsText(calls->ns)));
	item->setToolTip(column, QTStr("PluginManager.Performance.Encode.ToolTip")
					 .arg(QString::fromStdString(SourceProfilerMsText(calls->maxNs)),
					      QLocale().toString(static_cast<qulonglong>(calls->calls))));
}

void SetEncode(QTreeWidgetItem *item, const std::optional<SourceProfilerEncode> &encode)
{
	SetCalls(item, ColumnEncode, encode);
}

/* The output time (#6057), as the encode time. */
void SetOutput(QTreeWidgetItem *item, const std::optional<SourceProfilerEncode> &output)
{
	SetCalls(item, ColumnOutput, output);
}

/* The settings time (#6085): the slowest update or get_properties call,
 * with both callbacks' slowest call and calls in the tooltip; a row without
 * settings calls shows a dash. */
void SetSettings(QTreeWidgetItem *item, const SourceProfilerTimes &times)
{
	if (!times.update && !times.properties) {
		item->setText(ColumnSettings, QString::fromUtf8("\u2013"));
		return;
	}
	const SourceProfilerEncode none;
	const SourceProfilerEncode &update = times.update ? *times.update : none;
	const SourceProfilerEncode &properties = times.properties ? *times.properties : none;
	item->setText(ColumnSettings, QString::fromStdString(SourceProfilerMsText(
					      source_profiler_results_detail::SettingsMaxNs(times))));
	item->setToolTip(ColumnSettings, QTStr("PluginManager.Performance.Settings.ToolTip")
						 .arg(QString::fromStdString(SourceProfilerMsText(update.maxNs)),
						      QLocale().toString(static_cast<qulonglong>(update.calls)),
						      QString::fromStdString(SourceProfilerMsText(properties.maxNs)),
						      QLocale().toString(static_cast<qulonglong>(properties.calls))));
}

/* GPU memory (#6087): the peak in the run, with the live value, the
 * resources and the creates and destroys in the tooltip; a row without GPU
 * resources shows a dash. */
void SetGpuMemory(QTreeWidgetItem *item, const std::optional<SourceProfilerGpuMemory> &memory)
{
	if (!memory) {
		item->setText(ColumnGpuMemory, QString::fromUtf8("\u2013"));
		return;
	}
	item->setText(ColumnGpuMemory, QString::fromStdString(SourceProfilerMbText(memory->peakBytes)));
	item->setToolTip(ColumnGpuMemory, QTStr("PluginManager.Performance.GpuMemory.ToolTip")
						  .arg(QString::fromStdString(SourceProfilerMbText(memory->bytes)),
						       QLocale().toString(static_cast<qulonglong>(memory->resources)),
						       QLocale().toString(static_cast<qulonglong>(memory->creates)),
						       QLocale().toString(static_cast<qulonglong>(memory->destroys))));
}

void SetTimes(QTreeWidgetItem *item, const SourceProfilerTimes &times)
{
	SetAudioFilter(item, times.audioFilter);
	SetEncode(item, times.encode);
	SetOutput(item, times.output);
	SetSettings(item, times);
	SetGpuMemory(item, times.gpuMemory);
	item->setText(ColumnRenderAvg, QString::fromStdString(SourceProfilerMsText(times.renderAvgNs)));
	item->setText(ColumnRenderMax, QString::fromStdString(SourceProfilerMsText(times.renderMaxNs)));
	/* A row without GPU frames, in a run where other rows have them */
	item->setText(ColumnGpuAvg, times.gpuAvgNs ? QString::fromStdString(SourceProfilerMsText(*times.gpuAvgNs))
						   : QString::fromUtf8("\u2013"));
	/* The frame queue (#5992): a row that is not an async source shows a dash */
	const QString dash = QString::fromUtf8("\u2013");
	item->setText(ColumnQueueMax,
		      times.queue ? QLocale().toString(static_cast<qulonglong>(times.queue->max)) : dash);
	if (times.queue) {
		const qulonglong dropped = qulonglong{times.queue->dropped} + qulonglong{times.queue->refused};
		item->setText(ColumnDropped, QLocale().toString(dropped));
	} else {
		item->setText(ColumnDropped, dash);
	}
	item->setText(ColumnTickAvg, QString::fromStdString(SourceProfilerMsText(times.tickAvgNs)));
	item->setText(ColumnLate, QLocale().toString(static_cast<qulonglong>(times.lateFrames)));
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		item->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
	}
}

/* A source row's frame queue in detail (#5992) */
QString QueueToolTip(const SourceProfilerQueue &queue)
{
	return QTStr("PluginManager.Performance.Queue.ToolTip")
		.arg(QString::fromStdString(SourceProfilerMilliText(queue.inputFpsMilli)),
		     QString::fromStdString(SourceProfilerMilliText(queue.renderedFpsMilli)),
		     QString::fromStdString(SourceProfilerMilliText(queue.avgMilli)),
		     QLocale().toString(static_cast<qulonglong>(queue.dropped)),
		     QLocale().toString(static_cast<qulonglong>(queue.refused)));
}

/* An encoder's row under its plugin (#6046): "(video encoder)" or "(audio
 * encoder)" after its name, its encode time, and a dash in the source
 * columns. */
void SetEncoderRow(QTreeWidgetItem *child, const SourceProfilerSourceRow &encoder, QString name)
{
	name = QTStr(encoder.video ? "PluginManager.Performance.VideoEncoder"
				   : "PluginManager.Performance.AudioEncoder")
		       .arg(name);
	child->setText(ColumnName, name);
	child->setToolTip(ColumnName, QTStr("PluginManager.Performance.Encoder.ToolTip"));
	const QString dash = QString::fromUtf8("\u2013");
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		child->setText(column, dash);
		child->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
	}
	SetEncode(child, encoder.times.encode);
}

/* An output's row under its plugin (#6057): "(raw output)" or "(encoded
 * output)" after its name, its output time, and a dash in the other
 * columns. */
void SetOutputRow(QTreeWidgetItem *child, const SourceProfilerSourceRow &output, QString name)
{
	name = QTStr(output.encoded ? "PluginManager.Performance.EncodedOutput" : "PluginManager.Performance.RawOutput")
		       .arg(name);
	child->setText(ColumnName, name);
	child->setToolTip(ColumnName, QTStr("PluginManager.Performance.Output.RowToolTip"));
	const QString dash = QString::fromUtf8("\u2013");
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		child->setText(column, dash);
		child->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
	}
	SetOutput(child, output.times.output);
}

/* The optional columns show only when the results have their data; all of
 * them hide when there are no valid results. */
void ShowFilledColumns(QTreeWidget *table, const SourceProfilerResults &results)
{
	const bool valid = results.valid;
	table->setColumnHidden(ColumnGpuAvg, !valid || !results.hasGpu);
	table->setColumnHidden(ColumnQueueMax, !valid || !results.hasQueue);
	table->setColumnHidden(ColumnDropped, !valid || !results.hasQueue);
	table->setColumnHidden(ColumnAudioMax, !valid || !results.hasAudio);
	table->setColumnHidden(ColumnAudioIssues, !valid || !results.hasAudio);
	table->setColumnHidden(ColumnAudioFilter, !valid || !results.hasAudioFilter);
	table->setColumnHidden(ColumnEncode, !valid || !results.hasEncode);
	table->setColumnHidden(ColumnOutput, !valid || !results.hasOutput);
	table->setColumnHidden(ColumnSettings, !valid || !results.hasSettings);
	table->setColumnHidden(ColumnGpuMemory, !valid || !results.hasGpuMemory);
}

/* A source with GPU memory but no other values in the run (#6087): its GPU
 * memory, and a dash in the other columns. */
void SetGpuMemoryRow(QTreeWidgetItem *child, const SourceProfilerSourceRow &row, const QString &name)
{
	child->setText(ColumnName, name);
	child->setToolTip(ColumnName, QTStr("PluginManager.Performance.GpuMemory.RowToolTip"));
	const QString dash = QString::fromUtf8("\u2013");
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		child->setText(column, dash);
		child->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
	}
	SetGpuMemory(child, row.times.gpuMemory);
}

/* A settings row under its plugin (#6085): "(source settings)", "(encoder
 * settings)" or "(output settings)" after its name, its settings time, and
 * a dash in the other columns. */
void SetSettingsRow(QTreeWidgetItem *child, const SourceProfilerSourceRow &row, const QString &name)
{
	const char *key = row.kind == "encoder"  ? "PluginManager.Performance.EncoderSettings"
			  : row.kind == "output" ? "PluginManager.Performance.OutputSettings"
						 : "PluginManager.Performance.SourceSettings";
	child->setText(ColumnName, QTStr(key).arg(name));
	child->setToolTip(ColumnName, QTStr("PluginManager.Performance.Settings.RowToolTip"));
	const QString dash = QString::fromUtf8("\u2013");
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		child->setText(column, dash);
		child->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
	}
	SetSettings(child, row.times);
}

/* A source's row under its plugin: "(removed)" for a removed source, and
 * the frame queue in detail as the name's tooltip (#5992). An encoder's row
 * (#6046) has its encode time only. */
void AddSourceRow(QTreeWidgetItem *parent, const SourceProfilerSourceRow &source)
{
	auto *child = new QTreeWidgetItem(parent);
	QString name = QString::fromStdString(source.name);
	if (source.removed) {
		name = QTStr("PluginManager.Performance.Removed").arg(name);
	}
	if (source.encoder) {
		SetEncoderRow(child, source, name);
		return;
	}
	if (source.output) {
		SetOutputRow(child, source, name);
		return;
	}
	if (source.settings) {
		SetSettingsRow(child, source, name);
		return;
	}
	if (source.gpuMemoryOnly) {
		SetGpuMemoryRow(child, source, name);
		return;
	}
	child->setText(ColumnName, name);
	SetTimes(child, source.times);
	SetAudio(child, source.times.audio, true);
	if (source.times.queue) {
		child->setToolTip(ColumnName, QueueToolTip(*source.times.queue));
	}
}

} // namespace

namespace OBS {

SourceProfilerPage::SourceProfilerPage(std::map<std::string, std::string> names, QWidget *parent)
	: QWidget(parent),
	  displayNames(std::move(names))
{
	auto *layout = new QVBoxLayout(this);

	// 1. The header, like "Installed".
	auto *headerList = new idian::RowList(this);
	headerList->addHeader(new idian::ListHeader(headerList, QTStr("PluginManager.Section.Performance.Title"),
						    QTStr("PluginManager.Section.Performance.Description")));
	layout->addWidget(headerList);

	// 2. and 3. The duration and the Start / Stop button in one row.
	auto *controls = new QHBoxLayout();
	duration = new QComboBox(this);
	duration->addItem(QTStr("PluginManager.Performance.Duration.UntilStopped"));
	duration->addItem(QTStr("PluginManager.Performance.Duration.Minute"));
	duration->addItem(QTStr("PluginManager.Performance.Duration.Minutes").arg(5));
	duration->addItem(QTStr("PluginManager.Performance.Duration.Minutes").arg(10));
	duration->addItem(QTStr("PluginManager.Performance.Duration.Minutes").arg(30));
	duration->setCurrentIndex(SourceProfilerDefaultDuration);
	duration->setToolTip(QTStr("PluginManager.Performance.Duration.ToolTip"));
	controls->addWidget(duration);

	gpu = new QCheckBox(QTStr("PluginManager.Performance.Gpu"), this);
	gpu->setToolTip(QTStr("PluginManager.Performance.Gpu.ToolTip"));
	controls->addWidget(gpu);

	startStop = new QPushButton(this);
	connect(startStop, &QPushButton::clicked, this, &SourceProfilerPage::startOrStop);
	controls->addWidget(startStop);
	controls->addStretch();
	layout->addLayout(controls);

	// 4. The status line and active audio backend info.
	status = new QLabel(this);
	status->setWordWrap(true);
	layout->addWidget(status);

	audioBackend = new QLabel(this);
	audioBackend->setWordWrap(true);
	layout->addWidget(audioBackend);

	// 5. and 6. Plugins, with their sources as child rows.
	table = new QTreeWidget(this);
	table->setColumnCount(ColumnCount);
	table->setHeaderLabels(
		{QTStr("PluginManager.Performance.Column.Plugin"), QTStr("PluginManager.Performance.Column.RenderAvg"),
		 QTStr("PluginManager.Performance.Column.RenderMax"), QTStr("PluginManager.Performance.Column.GpuAvg"),
		 QTStr("PluginManager.Performance.Column.GpuMemory"),
		 QTStr("PluginManager.Performance.Column.QueueMax"), QTStr("PluginManager.Performance.Column.Dropped"),
		 QTStr("PluginManager.Performance.Column.AudioMax"),
		 QTStr("PluginManager.Performance.Column.AudioIssues"),
		 QTStr("PluginManager.Performance.Column.AudioFilter"),
		 QTStr("PluginManager.Performance.Column.Encode"), QTStr("PluginManager.Performance.Column.Output"),
		 QTStr("PluginManager.Performance.Column.Settings"), QTStr("PluginManager.Performance.Column.TickAvg"),
		 QTStr("PluginManager.Performance.Column.Late")});
	QTreeWidgetItem *header = table->headerItem();
	header->setToolTip(ColumnRenderAvg, QTStr("PluginManager.Performance.Column.RenderAvg.ToolTip"));
	header->setToolTip(ColumnRenderMax, QTStr("PluginManager.Performance.Column.RenderMax.ToolTip"));
	header->setToolTip(ColumnGpuAvg, QTStr("PluginManager.Performance.Column.GpuAvg.ToolTip"));
	header->setToolTip(ColumnGpuMemory, QTStr("PluginManager.Performance.Column.GpuMemory.ToolTip"));
	header->setToolTip(ColumnQueueMax, QTStr("PluginManager.Performance.Column.QueueMax.ToolTip"));
	header->setToolTip(ColumnDropped, QTStr("PluginManager.Performance.Column.Dropped.ToolTip"));
	header->setToolTip(ColumnAudioMax, QTStr("PluginManager.Performance.Column.AudioMax.ToolTip"));
	header->setToolTip(ColumnAudioIssues, QTStr("PluginManager.Performance.Column.AudioIssues.ToolTip"));
	header->setToolTip(ColumnAudioFilter, QTStr("PluginManager.Performance.Column.AudioFilter.ToolTip"));
	header->setToolTip(ColumnEncode, QTStr("PluginManager.Performance.Column.Encode.ToolTip"));
	header->setToolTip(ColumnOutput, QTStr("PluginManager.Performance.Column.Output.ToolTip"));
	header->setToolTip(ColumnSettings, QTStr("PluginManager.Performance.Column.Settings.ToolTip"));
	header->setToolTip(ColumnTickAvg, QTStr("PluginManager.Performance.Column.TickAvg.ToolTip"));
	header->setToolTip(ColumnLate, QTStr("PluginManager.Performance.Column.Late.ToolTip"));
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		header->setTextAlignment(column, Qt::AlignRight | Qt::AlignVCenter);
	}
	table->setRootIsDecorated(true);
	table->setUniformRowHeights(true);
	table->setSelectionMode(QAbstractItemView::NoSelection);
	table->header()->setStretchLastSection(false);
	table->header()->setSectionResizeMode(ColumnName, QHeaderView::Stretch);
	for (int column = ColumnRenderAvg; column < ColumnCount; column++) {
		table->header()->setSectionResizeMode(column, QHeaderView::ResizeToContents);
	}
	table->setColumnHidden(ColumnGpuAvg, true);
	table->setColumnHidden(ColumnGpuMemory, true);
	table->setColumnHidden(ColumnQueueMax, true);
	table->setColumnHidden(ColumnDropped, true);
	table->setColumnHidden(ColumnAudioMax, true);
	table->setColumnHidden(ColumnAudioIssues, true);
	table->setColumnHidden(ColumnAudioFilter, true);
	table->setColumnHidden(ColumnEncode, true);
	table->setColumnHidden(ColumnOutput, true);
	table->setColumnHidden(ColumnSettings, true);
	layout->addWidget(table, 1);

	// 7. The cost notice.
	auto *notice = new QFrame(this);
	notice->setLayout(new QVBoxLayout);
	notice->layout()->setContentsMargins(0, 0, 0, 0);
	notice->setProperty("class", "frame-notice");
	auto *noticeLabel = new QLabel(QTStr("PluginManager.Performance.Cost"), notice);
	noticeLabel->setAlignment(Qt::AlignCenter);
	notice->layout()->addWidget(noticeLabel);
	layout->addWidget(notice);

	timer = new QTimer(this);
	timer->setInterval(1000);
	connect(timer, &QTimer::timeout, this, &SourceProfilerPage::refresh);

	signal_handler_connect(obs_get_signal_handler(), "source_profiler_run_finished", runFinished, this);

	updateButton();
}

SourceProfilerPage::~SourceProfilerPage()
{
	/* The signal's mutex is held while a handler runs, so no handler is
	 * still inside runFinished() once this returns. */
	signal_handler_disconnect(obs_get_signal_handler(), "source_profiler_run_finished", runFinished, this);
}

void SourceProfilerPage::runFinished(void *data, calldata_t *)
{
	/* Graphics thread: read the results on the UI thread. */
	QMetaObject::invokeMethod(static_cast<SourceProfilerPage *>(data), "refresh", Qt::QueuedConnection);
}

void SourceProfilerPage::showEvent(QShowEvent *event)
{
	QWidget::showEvent(event);
	/* Every second while the page shows, so a run that obs-websocket or
	 * obs-mcp starts shows here too. */
	timer->start();
	shownValid = false;
	refresh();
}

void SourceProfilerPage::hideEvent(QHideEvent *event)
{
	QWidget::hideEvent(event);
	timer->stop();
}

void SourceProfilerPage::startOrStop()
{
	startError.clear();
	if (active) {
		calldata_t cd = {};
		proc_handler_call(obs_get_proc_handler(), "source_profiler_run_stop", &cd);
		calldata_free(&cd);
	} else {
		calldata_t cd = {};
		calldata_set_bool(&cd, "gpu", gpu->isChecked());
		calldata_set_int(&cd, "seconds", SourceProfilerDurationSeconds(duration->currentIndex()));
		bool started = proc_handler_call(obs_get_proc_handler(), "source_profiler_run_start", &cd) &&
			       calldata_bool(&cd, "started");
		calldata_free(&cd);
		if (!started) {
			startError = QTStr("PluginManager.Performance.Status.StartFailed");
		}
	}
	refresh();
}

void SourceProfilerPage::refresh()
{
	if (!isVisible()) {
		return;
	}

	SourceProfilerStatus runStatus = SourceProfilerParseStatus(ProfilerJson("source_profiler_run_status").c_str());
	bool wasActive = active;
	active = runStatus.valid && runStatus.active;
	/* A run shows what it measures, also one a client started */
	if (active) {
		gpu->setChecked(runStatus.gpu);
	}
	showStatus(runStatus);

	if (audioBackend) {
		const AudioBackendInfo::Summary audioInfo =
			AudioBackendInfo::QuerySummary(nullptr, App()->InputAudioSource());
		audioBackend->setText(QTStr("PluginManager.Performance.AudioBackend")
					      .arg(QString::fromStdString(audioInfo.displayText)));
		audioBackend->setToolTip(QString::fromStdString(audioInfo.detailText));
	}

	/* Between runs the results do not change: keep the table as it is. */
	if (active || wasActive || !shownValid || runStatus.frames != shownFrames) {
		showResults(
			SourceProfilerParseResults(ProfilerJson("source_profiler_run_results").c_str(), displayNames));
		shownValid = true;
		shownFrames = runStatus.frames;
	}
	updateButton();
}

void SourceProfilerPage::showStatus(const SourceProfilerStatus &runStatus)
{
	QString frames = QLocale().toString(static_cast<qulonglong>(runStatus.frames));
	if (!startError.isEmpty()) {
		status->setText(startError);
	} else if (!runStatus.valid) {
		status->setText(QTStr("PluginManager.Performance.Status.Unavailable"));
	} else if (runStatus.active && runStatus.secondsLeft) {
		status->setText(QTStr("PluginManager.Performance.Status.Running")
					.arg(QString::fromStdString(SourceProfilerTimeLeftText(*runStatus.secondsLeft)),
					     frames));
	} else if (runStatus.active) {
		status->setText(QTStr("PluginManager.Performance.Status.RunningUntilStopped").arg(frames));
	} else if (runStatus.frames > 0) {
		status->setText(QTStr("PluginManager.Performance.Status.Finished").arg(frames));
	} else {
		status->setText(QTStr("PluginManager.Performance.Status.None"));
	}
}

void SourceProfilerPage::showResults(const SourceProfilerResults &results)
{
	// Keep the rows the user opened.
	QSet<QString> expanded;
	for (int i = 0; i < table->topLevelItemCount(); i++) {
		QTreeWidgetItem *item = table->topLevelItem(i);
		if (item->isExpanded()) {
			expanded.insert(item->data(ColumnName, Qt::UserRole).toString());
		}
	}

	int scroll = table->verticalScrollBar()->value();
	table->clear();
	ShowFilledColumns(table, results);
	if (!results.valid) {
		return;
	}

	for (const SourceProfilerPluginRow &plugin : results.plugins) {
		auto *item = new QTreeWidgetItem(table);
		QString key = QString::fromStdString(plugin.plugin);
		item->setData(ColumnName, Qt::UserRole, key);
		item->setText(ColumnName, QString::fromStdString(plugin.displayName));
		SetTimes(item, plugin.times);
		SetAudio(item, plugin.times.audio, false);

		for (const SourceProfilerSourceRow &source : plugin.sources) {
			AddSourceRow(item, source);
		}
		item->setExpanded(expanded.contains(key));
	}
	table->verticalScrollBar()->setValue(scroll);
}

void SourceProfilerPage::updateButton()
{
	startStop->setText(QTStr(active ? "PluginManager.Performance.Stop" : "PluginManager.Performance.Start"));
	startStop->setToolTip(
		QTStr(active ? "PluginManager.Performance.Stop.ToolTip" : "PluginManager.Performance.Start.ToolTip"));
	duration->setEnabled(!active);
	gpu->setEnabled(!active);
}

} // namespace OBS
