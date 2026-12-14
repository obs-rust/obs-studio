#pragma once

#include <QPainter>
#include <QPixmapCache>

namespace idian {
// QPixmapCache bounds memory and evicts cold entries across theme changes.
inline QPixmap tintedPixmap(const QPixmap &src, const QColor &color)
{
	if (src.isNull()) {
		return src;
	}
	const auto key =
		QStringLiteral("idian.tint.%1.%2").arg(src.cacheKey()).arg(static_cast<quint64>(color.rgba64()));
	QPixmap result;
	if (QPixmapCache::find(key, &result)) {
		return result;
	}
	QImage img = src.toImage();
	QPainter p(&img);
	p.setCompositionMode(QPainter::CompositionMode_SourceIn);
	p.fillRect(img.rect(), color);
	p.end();
	result = QPixmap::fromImage(img);
	QPixmapCache::insert(key, result);
	return result;
}
} // namespace idian
