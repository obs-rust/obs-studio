#pragma once

#include "SourceToolbarLazy.hpp"

#include <obs.hpp>

#include <QWidget>

class SourceToolbar : public QWidget {
	Q_OBJECT

	OBSWeakSource weakSource;
	SourceToolbarLazy::PropertyLoadGuard propGuard;

protected:
	OBSProperties props;
	OBSDataAutoRelease oldData;

	obs_properties_t *EnsureProperties(obs_source_t *source);
	void InvalidateProperties();
	bool HasLoadedProperties() const { return propGuard.IsLoaded(); }
	SourceToolbarLazy::PropertyLoadToken BeginPropertyLoad() { return propGuard.BeginRequest(); }
	bool CommitLoadedProperties(const SourceToolbarLazy::PropertyLoadToken &token, OBSProperties loadedProps);

	void SaveOldProperties(obs_source_t *source);
	void SetUndoProperties(obs_source_t *source, bool repeatable = false);

public:
	SourceToolbar(QWidget *parent, OBSSource source);
	~SourceToolbar() override;

	OBSSource GetSource() { return OBSGetStrongRef(weakSource); }

public slots:
	virtual void Update() {}
};
