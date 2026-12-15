/******************************************************************************
    Copyright (C) 2023 by Dennis Sädtler <dennis@obsproject.com>

    This program is free software: you can redistribute it and/or modify
    it under the terms of the GNU General Public License as published by
    the Free Software Foundation, either version 2 of the License, or
    (at your option) any later version.

    This program is distributed in the hope that it will be useful,
    but WITHOUT ANY WARRANTY; without even the implied warranty of
    MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
    GNU General Public License for more details.

    You should have received a copy of the GNU General Public License
    along with this program.  If not, see <http://www.gnu.org/licenses/>.
******************************************************************************/

#include "frontend/build/frontend-app.pch.hpp"

using namespace std;

struct CFParser {
	cf_parser cfp = {};
	~CFParser() { cf_parser_free(&cfp); }
	operator cf_parser *() { return &cfp; }
	cf_parser *operator->() { return &cfp; }
};

struct ThemeScanState {
	bool inBlockComment = false;
	bool inLineComment = false;
	bool inSingleQuote = false;
	bool inDoubleQuote = false;
};

static bool AdvanceActiveQuoteOrComment(const char *buf, qsizetype n, qsizetype &i, ThemeScanState &st)
{
	const char ch = buf[i];
	if (st.inLineComment) {
		st.inLineComment = (ch != '\n');
		return true;
	}
	if (st.inBlockComment) {
		if (ch == '*' && i + 1 < n && buf[i + 1] == '/') {
			st.inBlockComment = false;
			++i;
		}
		return true;
	}
	if (st.inSingleQuote || st.inDoubleQuote) {
		const char quote = st.inSingleQuote ? '\'' : '"';
		if (ch == '\\') {
			++i;
		} else if (ch == quote) {
			st.inSingleQuote = false;
			st.inDoubleQuote = false;
		}
		return true;
	}
	return false;
}

static bool TryEnterQuoteOrComment(const char *buf, qsizetype n, qsizetype &i, ThemeScanState &st)
{
	const char ch = buf[i];
	if (ch == '/' && i + 1 < n) {
		if (buf[i + 1] == '*') {
			st.inBlockComment = true;
			++i;
			return true;
		}
		if (buf[i + 1] == '/') {
			st.inLineComment = true;
			++i;
			return true;
		}
	}
	if (ch == '\'' || ch == '"') {
		st.inSingleQuote = (ch == '\'');
		st.inDoubleQuote = (ch == '"');
		return true;
	}
	return false;
}

static bool MatchesThemeMarkerAt(const char *buf, qsizetype n, qsizetype i, std::string_view marker)
{
	const qsizetype mLen = static_cast<qsizetype>(marker.size());
	if (i + mLen > n || buf[i] != marker[0]) {
		return false;
	}
	if (std::memcmp(buf + i, marker.data(), marker.size()) != 0) {
		return false;
	}
	if (i + mLen == n) {
		return true;
	}
	const unsigned char next = static_cast<unsigned char>(buf[i + mLen]);
	return !std::isalnum(next) && next != '_';
}

struct ThemeBlockScan {
	bool foundMarker = false;
	bool seekingOpen = false;
	int braceDepth = 0;
};

static bool StepThemeBlockScan(const char *buf, qsizetype n, qsizetype &i, std::string_view marker,
			       ThemeBlockScan &scan)
{
	if (!scan.foundMarker) {
		if (MatchesThemeMarkerAt(buf, n, i, marker)) {
			scan.foundMarker = true;
			scan.seekingOpen = true;
			i += static_cast<qsizetype>(marker.size()) - 1;
		}
		return false;
	}
	if (scan.seekingOpen) {
		if (buf[i] == '{') {
			scan.seekingOpen = false;
			scan.braceDepth = 1;
		}
		return false;
	}
	if (buf[i] == '{') {
		++scan.braceDepth;
	} else if (buf[i] == '}' && --scan.braceDepth == 0) {
		return true;
	}
	return false;
}

/* Locate the byte offset just past the closing '}' of a top-level
 * `@OBSTheme* { ... }` block, ignoring comments and quoted strings. */
static qsizetype FindThemeBlockEnd(const QByteArray &data, std::string_view marker, bool &foundMarker)
{
	foundMarker = false;
	if (marker.empty()) {
		return -1;
	}

	const char *buf = data.constData();
	const qsizetype n = data.size();
	ThemeScanState st;
	ThemeBlockScan scan;

	for (qsizetype i = 0; i < n; ++i) {
		if (AdvanceActiveQuoteOrComment(buf, n, i, st) || TryEnterQuoteOrComment(buf, n, i, st)) {
			continue;
		}
		if (StepThemeBlockScan(buf, n, i, marker, scan)) {
			foundMarker = true;
			return i + 1;
		}
	}

	foundMarker = scan.foundMarker;
	return -1;
}

/* Return the prefix of a theme file through the closing '}' of its
 * `@OBSThemeMeta { ... }` block so startup metadata scanning skips lexing
 * the remaining 50-100 KB of QSS rules (#6577). */
static QByteArray SliceThemeMetaBlock(const QByteArray &data)
{
	bool found = false;
	const qsizetype end = FindThemeBlockEnd(data, "@OBSThemeMeta", found);
	return end >= 0 ? data.left(end) : data;
}

/* Return the prefix through the closing '}' of `@OBSThemeVars { ... }`, or an
 * empty array when the file defines no `@OBSThemeVars` block, so variable
 * parsing never lexes the trailing 50-100 KB of QSS rules (#6891). */
static QByteArray SliceThemeVarsBlock(const QByteArray &data)
{
	bool found = false;
	const qsizetype end = FindThemeBlockEnd(data, "@OBSThemeVars", found);
	if (!found) {
		return {};
	}
	return end >= 0 ? data.left(end) : data;
}

static QByteArray ReadThemeMetaPrefix(QFile &themeFile)
{
	QByteArray data;
	constexpr qint64 kChunkSize = 2048;
	while (!themeFile.atEnd()) {
		const QByteArray chunk = themeFile.read(kChunkSize);
		if (chunk.isEmpty()) {
			break;
		}
		data.append(chunk);
		bool found = false;
		const qsizetype end = FindThemeBlockEnd(data, "@OBSThemeMeta", found);
		if (end >= 0) {
			return data.left(end);
		}
	}
	return data;
}

static optional<OBSTheme> ParseThemeMeta(const QString &path)
{
	QFile themeFile(path);
	if (!themeFile.open(QIODeviceBase::ReadOnly)) {
		return nullopt;
	}

	OBSTheme meta;
	const QByteArray metaSlice = ReadThemeMetaPrefix(themeFile);
	CFParser cfp;
	int ret;

	if (!cf_parser_parse(cfp, metaSlice.constData(), QT_TO_UTF8(path))) {
		return nullopt;
	}

	if (cf_token_is(cfp, "@") || cf_go_to_token(cfp, "@", nullptr)) {
		while (cf_next_token(cfp)) {
			if (cf_token_is(cfp, "OBSThemeMeta")) {
				break;
			}

			if (!cf_go_to_token(cfp, "@", nullptr)) {
				return nullopt;
			}
		}

		if (!cf_token_is(cfp, "OBSThemeMeta")) {
			return nullopt;
		}

		if (!cf_next_token(cfp)) {
			return nullopt;
		}

		if (!cf_token_is(cfp, "{")) {
			return nullopt;
		}

		for (;;) {
			if (!cf_next_token(cfp)) {
				return nullopt;
			}

			ret = cf_token_is_type(cfp, CFTOKEN_NAME, "name", nullptr);
			if (ret != PARSE_SUCCESS) {
				break;
			}

			string name(cfp->cur_token->str.array, cfp->cur_token->str.len);

			ret = cf_next_token_should_be(cfp, ":", ";", nullptr);
			if (ret != PARSE_SUCCESS) {
				continue;
			}

			if (!cf_next_token(cfp)) {
				return nullopt;
			}

			ret = cf_token_is_type(cfp, CFTOKEN_STRING, "value", ";");

			if (ret != PARSE_SUCCESS) {
				continue;
			}

			BPtr str = cf_literal_to_str(cfp->cur_token->str.array, cfp->cur_token->str.len);

			if (str) {
				if (name == "dark") {
					meta.isDark = strcmp(str, "true") == 0;
				} else if (name == "extends") {
					meta.extends = str;
				} else if (name == "author") {
					meta.author = str;
				} else if (name == "id") {
					meta.id = str;
				} else if (name == "name") {
					meta.name = str;
				}
			}

			if (!cf_go_to_token(cfp, ";", nullptr)) {
				return nullopt;
			}
		}
	}

	auto filepath = filesystem::u8path(path.toStdString());
	meta.isBaseTheme = filepath.extension() == ".obt";
	meta.filename = filepath.stem();

	if (meta.id.isEmpty() || meta.name.isEmpty() || (!meta.isBaseTheme && meta.extends.isEmpty())) {
		/* Theme is invalid */
		return nullopt;
	} else {
		meta.location = absolute(filepath);
		meta.isHighContrast = path.endsWith(".oha");
		meta.isVisible = !path.contains("System");
	}

	return meta;
}

static bool ParseVarName(CFParser &cfp, QString &value)
{
	int ret;

	ret = cf_next_token_should_be(cfp, "(", ";", nullptr);
	if (ret != PARSE_SUCCESS) {
		return false;
	}
	ret = cf_next_token_should_be(cfp, "-", ";", nullptr);
	if (ret != PARSE_SUCCESS) {
		return false;
	}
	ret = cf_next_token_should_be(cfp, "-", ";", nullptr);
	if (ret != PARSE_SUCCESS) {
		return false;
	}
	if (!cf_next_token(cfp)) {
		return false;
	}

	value = QString::fromUtf8(cfp->cur_token->str.array, static_cast<qsizetype>(cfp->cur_token->str.len));

	ret = cf_next_token_should_be(cfp, ")", ";", nullptr);
	if (ret != PARSE_SUCCESS) {
		return false;
	}

	return !value.isEmpty();
}

static QColor ParseColor(CFParser &cfp)
{
	const char *array;
	uint32_t color = 0;
	QColor res(QColor::Invalid);

	if (cf_token_is(cfp, "#")) {
		if (!cf_next_token(cfp)) {
			return res;
		}

		color = static_cast<uint32_t>(strtol(cfp->cur_token->str.array, nullptr, 16));
	} else if (cf_token_is(cfp, "rgb")) {
		int ret = cf_next_token_should_be(cfp, "(", ";", nullptr);
		if (ret != PARSE_SUCCESS || !cf_next_token(cfp)) {
			return res;
		}

		array = cfp->cur_token->str.array;
		color |= static_cast<uint32_t>(strtol(array, nullptr, 10)) << 16;

		ret = cf_next_token_should_be(cfp, ",", ";", nullptr);
		if (ret != PARSE_SUCCESS || !cf_next_token(cfp)) {
			return res;
		}

		array = cfp->cur_token->str.array;
		color |= static_cast<uint32_t>(strtol(array, nullptr, 10)) << 8;

		ret = cf_next_token_should_be(cfp, ",", ";", nullptr);
		if (ret != PARSE_SUCCESS || !cf_next_token(cfp)) {
			return res;
		}

		array = cfp->cur_token->str.array;
		color |= static_cast<uint32_t>(strtol(array, nullptr, 10));

		ret = cf_next_token_should_be(cfp, ")", ";", nullptr);
		if (ret != PARSE_SUCCESS) {
			return res;
		}
	} else if (cf_token_is(cfp, "bikeshed")) {
		color |= static_cast<uint32_t>(QRandomGenerator::global()->bounded(INT8_MAX)) << 16;
		color |= static_cast<uint32_t>(QRandomGenerator::global()->bounded(INT8_MAX)) << 8;
		color |= static_cast<uint32_t>(QRandomGenerator::global()->bounded(INT8_MAX));
	}

	res = color;
	return res;
}

static bool ParseMath(CFParser &cfp, QStringList &values, vector<OBSThemeVariable> &vars)
{
	int ret = cf_next_token_should_be(cfp, "(", ";", nullptr);
	if (ret != PARSE_SUCCESS) {
		return false;
	}
	if (!cf_next_token(cfp)) {
		return false;
	}

	while (!cf_token_is(cfp, ")")) {
		if (cf_token_is(cfp, ";")) {
			break;
		}

		if (cf_token_is(cfp, "calc") || cf_token_is(cfp, "max") || cf_token_is(cfp, "min")) {
			/* Internal math operations do not have proper names.
			 * They are anonymous variables */
			OBSThemeVariable var;
			QStringList subvalues;

			var.name = QString("__unnamed_%1").arg(QRandomGenerator::global()->generate64());

			OBSThemeVariable::VariableType varType;
			if (cf_token_is(cfp, "calc")) {
				varType = OBSThemeVariable::Calc;
			} else if (cf_token_is(cfp, "max")) {
				varType = OBSThemeVariable::Max;
			} else {
				/* The enclosing branch only admits calc/max/min. */
				varType = OBSThemeVariable::Min;
			}

			if (!ParseMath(cfp, subvalues, vars)) {
				return false;
			}

			var.type = varType;
			var.value = subvalues;
			values << var.name;
			vars.push_back(std::move(var));
		} else if (cf_token_is(cfp, "var")) {
			QString value;
			if (!ParseVarName(cfp, value)) {
				return false;
			}

			values << value;
		} else {
			values << QString::fromUtf8(cfp->cur_token->str.array,
						    static_cast<qsizetype>(cfp->cur_token->str.len));
		}

		if (!cf_next_token(cfp)) {
			return false;
		}
	}

	return !values.isEmpty();
}

static vector<OBSThemeVariable> ParseThemeVariables(const QByteArray &themeData)
{
	CFParser cfp;
	int ret;

	std::vector<OBSThemeVariable> vars;

	const QByteArray varsSlice = SliceThemeVarsBlock(themeData);
	if (varsSlice.isEmpty()) {
		return vars;
	}

	if (!cf_parser_parse(cfp, varsSlice.constData(), nullptr)) {
		return vars;
	}

	if (!cf_token_is(cfp, "@") && !cf_go_to_token(cfp, "@", nullptr)) {
		return vars;
	}

	while (cf_next_token(cfp)) {
		if (cf_token_is(cfp, "OBSThemeVars")) {
			break;
		}

		if (!cf_go_to_token(cfp, "@", nullptr)) {
			return vars;
		}
	}

	if (!cf_next_token(cfp)) {
		return {};
	}

	if (!cf_token_is(cfp, "{")) {
		return {};
	}

	for (;;) {
		if (!cf_next_token(cfp)) {
			return vars;
		}

		if (!cf_token_is(cfp, "-")) {
			return vars;
		}

		ret = cf_next_token_should_be(cfp, "-", ";", nullptr);
		if (ret != PARSE_SUCCESS) {
			continue;
		}

		if (!cf_next_token(cfp)) {
			return vars;
		}

		ret = cf_token_is_type(cfp, CFTOKEN_NAME, "key", nullptr);
		if (ret != PARSE_SUCCESS) {
			break;
		}

		QString key =
			QString::fromUtf8(cfp->cur_token->str.array, static_cast<qsizetype>(cfp->cur_token->str.len));
		OBSThemeVariable var;
		var.name = key;

		const QString osPrefix = GetPlatformThemePrefix();

		if (key.startsWith(osPrefix) && key.length() > osPrefix.length()) {
			var.name = key.sliced(osPrefix.length());
		}

		ret = cf_next_token_should_be(cfp, ":", ";", nullptr);
		if (ret != PARSE_SUCCESS) {
			continue;
		}

		if (!cf_next_token(cfp)) {
			return vars;
		}

		/* Special values passed to the theme by OBS are prefixed with 'obs', so we
		 * prevent theme variables from using it as a prefix. */
		if (key.startsWith("obs")) {
			continue;
		}

		if (cfp->cur_token->type == CFTOKEN_NUM) {
			const char *ch = cfp->cur_token->str.array;
			const char *end = ch + cfp->cur_token->str.len;
			double f = os_strtod(ch);

			var.value = f;
			var.type = OBSThemeVariable::Number;

			/* Look for a suffix and mark variable as size if it exists */
			while (ch < end) {
				if (!isdigit(*ch) && !isspace(*ch) && *ch != '.') {
					var.suffix = QString::fromUtf8(ch, end - ch);
					var.type = OBSThemeVariable::Size;
					break;
				}
				ch++;
			}
		} else if (cf_token_is(cfp, "rgb") || cf_token_is(cfp, "#") || cf_token_is(cfp, "bikeshed")) {
			QColor color = ParseColor(cfp);
			if (!color.isValid()) {
				continue;
			}

			var.value = color;
			var.type = OBSThemeVariable::Color;
		} else if (cf_token_is(cfp, "var")) {
			QString value;

			if (!ParseVarName(cfp, value)) {
				continue;
			}

			var.value = value;
			var.type = OBSThemeVariable::Alias;
		} else if (cf_token_is(cfp, "calc") || cf_token_is(cfp, "max") || cf_token_is(cfp, "min")) {
			QStringList values;

			if (cf_token_is(cfp, "calc")) {
				var.type = OBSThemeVariable::Calc;
			} else if (cf_token_is(cfp, "max")) {
				var.type = OBSThemeVariable::Max;
			} else if (cf_token_is(cfp, "min")) {
				var.type = OBSThemeVariable::Min;
			}

			if (!ParseMath(cfp, values, vars)) {
				continue;
			}

			var.value = values;
		} else {
			var.type = OBSThemeVariable::String;
			BPtr strVal = cf_literal_to_str(cfp->cur_token->str.array, cfp->cur_token->str.len);
			var.value = QString::fromUtf8(strVal.Get());
		}

		if (!cf_next_token(cfp)) {
			return vars;
		}

		if (cf_token_is(cfp, "!") &&
		    cf_next_token_should_be(cfp, "editable", nullptr, nullptr) == PARSE_SUCCESS) {
			if (var.type == OBSThemeVariable::Calc || var.type == OBSThemeVariable::Max ||
			    var.type == OBSThemeVariable::Min || var.type == OBSThemeVariable::Alias) {
				blog(LOG_WARNING, "Math or alias variable type cannot be editable: %s",
				     QT_TO_UTF8(var.name));
			} else {
				var.editable = true;
			}
		}

		vars.push_back(std::move(var));

		if (!cf_token_is(cfp, ";") && !cf_go_to_token(cfp, ";", nullptr)) {
			return vars;
		}
	}

	return vars;
}

static void ScanThemeDirectory(const std::string &themeDir, const QStringList &filters,
			       QHash<QString, OBSTheme> &discovered)
{
	if (themeDir.empty()) {
		return;
	}
	QDirIterator it(QString::fromStdString(themeDir), filters, QDir::Files);
	while (it.hasNext()) {
		auto theme = ParseThemeMeta(it.next());
		if (theme && !discovered.contains(theme->id)) {
			discovered[theme->id] = std::move(*theme);
		}
	}
}

static bool ValidateThemeAncestorLink(const OBSTheme &theme, const OBSTheme &parent)
{
	if (theme.isBaseTheme && !parent.isBaseTheme) {
		blog(LOG_ERROR, R"(Ancestor "%s" of base theme "%s" is not a base theme!)", QT_TO_UTF8(parent.id),
		     QT_TO_UTF8(theme.id));
		return false;
	}
	if (parent.id == theme.id || theme.dependencies.contains(parent.id)) {
		blog(LOG_ERROR, R"(Dependency chain of "%s" ("%s") contains recursion!)", QT_TO_UTF8(theme.id),
		     QT_TO_UTF8(parent.id));
		return false;
	}
	if (parent.extends.isEmpty() && !parent.isBaseTheme) {
		blog(LOG_ERROR, R"(Final ancestor of "%s" ("%s") is not a base theme!)", QT_TO_UTF8(theme.id),
		     QT_TO_UTF8(parent.id));
		return false;
	}
	return true;
}

static bool ResolveThemeAncestors(OBSTheme &theme, const QHash<QString, OBSTheme> &discovered)
{
	if (theme.extends.isEmpty()) {
		if (!theme.isBaseTheme) {
			blog(LOG_ERROR, R"(Theme "%s" is not base, but does not specify parent!)",
			     QT_TO_UTF8(theme.id));
			return false;
		}
		return true;
	}

	QString parentId = theme.extends;
	while (!parentId.isEmpty()) {
		const auto parentIt = discovered.constFind(parentId);
		if (parentIt == discovered.cend()) {
			blog(LOG_ERROR, R"(Theme "%s" is missing ancestor "%s"!)", QT_TO_UTF8(theme.id),
			     QT_TO_UTF8(parentId));
			return false;
		}

		const OBSTheme &parent = parentIt.value();
		if (!ValidateThemeAncestorLink(theme, parent)) {
			return false;
		}

		/* Mark this theme as a variant of first parent that is a base theme. */
		if (!theme.isBaseTheme && parent.isBaseTheme && theme.parent.isEmpty()) {
			theme.parent = parent.id;
		}

		theme.dependencies.push_front(parent.id);
		parentId = parent.extends;
	}

	return true;
}

static QHash<QString, OBSTheme> DiscoverThemes(const std::string &installThemeDir, const std::string &userThemeDir)
{
	QHash<QString, OBSTheme> discovered;
	const QStringList filters = {
		QStringLiteral("*.obt"), // OBS Base Theme
		QStringLiteral("*.ovt"), // OBS Variant Theme
		QStringLiteral("*.oha"), // OBS High-contrast Adjustment layer
	};

	ScanThemeDirectory(installThemeDir, filters, discovered);
	ScanThemeDirectory(userThemeDir, filters, discovered);

	/* Build dependency tree for all themes, removing ones that have items missing. */
	QSet<QString> invalid;
	for (auto it = discovered.begin(); it != discovered.end(); ++it) {
		if (!ResolveThemeAncestors(it.value(), discovered)) {
			invalid.insert(it.value().id);
		}
	}

	for (const QString &name : std::as_const(invalid)) {
		discovered.remove(name);
	}

	return discovered;
}

static bool ResolveVariable(const QHash<QString, OBSThemeVariable> &vars, OBSThemeVariable &var)
{
	if (var.type != OBSThemeVariable::Alias) {
		return true;
	}

	QString key = var.value.toString();
	while (vars[key].type == OBSThemeVariable::Alias) {
		key = vars[key].value.toString();

		if (!vars.contains(key)) {
			blog(LOG_ERROR, R"(Variable "%s" (aliased by "%s") does not exist!)", QT_TO_UTF8(key),
			     QT_TO_UTF8(var.name));
			return false;
		}
	}

	var = vars[key];

	return true;
}

static QString EvalMath(const QHash<QString, OBSThemeVariable> &vars, const OBSThemeVariable &var,
			const OBSThemeVariable::VariableType type, const int recursion = 0);

static OBSThemeVariable ParseMathVariable(const QHash<QString, OBSThemeVariable> &vars, const QString &value,
					  const int recursion = 0)
{
	OBSThemeVariable var;
	const QByteArray utf8 = value.toUtf8();
	const char *data = utf8.constData();

	if (isdigit(*data)) {
		double f = os_strtod(data);
		var.type = OBSThemeVariable::Number;
		var.value = f;

		const char *dataEnd = data + utf8.size();
		while (data < dataEnd) {
			if (*data && !isdigit(*data) && *data != '.') {
				var.suffix = QString::fromUtf8(data, dataEnd - data);
				var.type = OBSThemeVariable::Size;
				break;
			}

			data++;
		}
	} else {
		/* Treat value as an alias/key and resolve it */
		var.type = OBSThemeVariable::Alias;
		var.value = value;
		ResolveVariable(vars, var);

		/* Handle nested math calculations */
		if (var.type == OBSThemeVariable::Calc || var.type == OBSThemeVariable::Max ||
		    var.type == OBSThemeVariable::Min) {
			QString val = EvalMath(vars, var, var.type, recursion + 1);
			var = ParseMathVariable(vars, val);
		}

		/* Only number or size would be valid here */
		if (var.type != OBSThemeVariable::Number && var.type != OBSThemeVariable::Size) {
			blog(LOG_ERROR, "Math operand is not a size or number: %s %s %d", QT_TO_UTF8(var.name),
			     QT_TO_UTF8(var.value.toString()), var.type);
			throw invalid_argument("Operand not of numeric type");
		}
	}

	return var;
}

static QString EvalMath(const QHash<QString, OBSThemeVariable> &vars, const OBSThemeVariable &var,
			const OBSThemeVariable::VariableType type, const int recursion)
{
	if (recursion >= 10) {
		/* Abort after 10 levels of recursion */
		blog(LOG_ERROR, "Maximum recursion levels hit!");
		return "'Invalid expression'";
	}

	if (type != OBSThemeVariable::Calc && type != OBSThemeVariable::Max && type != OBSThemeVariable::Min) {
		blog(LOG_ERROR, "Invalid type for math operation!");
		return "'Invalid expression'";
	}

	QStringList args = var.value.toStringList();
	QString &opt = args[1];
	if (type == OBSThemeVariable::Calc && (opt != '*' && opt != '+' && opt != '-' && opt != '/')) {
		blog(LOG_ERROR, "Unknown/invalid calc() operator: %s", QT_TO_UTF8(opt));
		return "'Invalid expression'";
	}

	if ((type == OBSThemeVariable::Max || type == OBSThemeVariable::Min) && opt != ',') {
		blog(LOG_ERROR, "Invalid math separator: %s", QT_TO_UTF8(opt));
		return "'Invalid expression'";
	}

	if (args.length() != 3) {
		blog(LOG_ERROR, "Math parse had invalid number of arguments: %lld (%s)", args.length(),
		     QT_TO_UTF8(args.join(", ")));
		return "'Invalid expression'";
	}

	OBSThemeVariable val1, val2;
	try {
		val1 = ParseMathVariable(vars, args[0], 0);
		val2 = ParseMathVariable(vars, args[2], 0);
	} catch (...) {
		return "'Invalid expression'";
	}

	/* Ensure that suffixes match (if any) */
	if (!val1.suffix.isEmpty() && !val2.suffix.isEmpty() && val1.suffix != val2.suffix) {
		blog(LOG_ERROR, "Math operation requires suffixes to match or only one to be present! %s != %s",
		     QT_TO_UTF8(val1.suffix), QT_TO_UTF8(val2.suffix));
		return "'Invalid expression'";
	}

	double d1 = val1.userValue.isValid() ? val1.userValue.toDouble() : val1.value.toDouble();
	double d2 = val2.userValue.isValid() ? val2.userValue.toDouble() : val2.value.toDouble();

	if (!isfinite(d1) || !isfinite(d2)) {
		blog(LOG_ERROR,
		     "At least one invalid math value:"
		     " op1: %f, op2: %f",
		     d1, d2);
		return "'Invalid expression'";
	}

	double val = numeric_limits<double>::quiet_NaN();

	if (type == OBSThemeVariable::Calc) {
		if (opt == "+") {
			val = d1 + d2;
		} else if (opt == "-") {
			val = d1 - d2;
		} else if (opt == "*") {
			val = d1 * d2;
		} else if (opt == "/") {
			val = d1 / d2;
		}

		if (!isnormal(val)) {
			blog(LOG_ERROR, "Invalid calc() resulted in non-normal number: %f %s %f = %f", d1,
			     QT_TO_UTF8(opt), d2, val);
			return "'Invalid expression'";
		}
	} else if (type == OBSThemeVariable::Max) {
		val = d1 > d2 ? d1 : d2;
	} else if (type == OBSThemeVariable::Min) {
		val = d1 < d2 ? d1 : d2;
	}

	bool isInteger = ceill(val) == val;
	QString result = QString::number(val, 'f', isInteger ? 0 : -1);

	/* Carry-over suffix */
	if (!val1.suffix.isEmpty()) {
		result += val1.suffix;
	} else if (!val2.suffix.isEmpty()) {
		result += val2.suffix;
	}

	return result;
}

static qsizetype FindEndOfOBSMetadata(const QString &content)
{
	/* Find end of last OBS-specific section and strip it, kinda jank but should work */
	qsizetype end = 0;

	for (auto section : {"OBSThemeMeta", "OBSThemeVars", "OBSTheme"}) {
		qsizetype idx = content.indexOf(section, 0);
		if (idx > end) {
			end = content.indexOf('}', idx) + 1;
		}
	}

	return end;
}

static QString FormatThemeVariableValue(const QHash<QString, OBSThemeVariable> &vars, const OBSThemeVariable &var)
{
	QString replace;
	QVariant value = var.userValue.isValid() ? var.userValue : var.value;

	if (var.type == OBSThemeVariable::Color) {
		replace = value.value<QColor>().name(QColor::HexRgb);
	} else if (var.type == OBSThemeVariable::Calc || var.type == OBSThemeVariable::Max ||
		   var.type == OBSThemeVariable::Min) {
		replace = EvalMath(vars, var, var.type);
	} else if (var.type == OBSThemeVariable::Size || var.type == OBSThemeVariable::Number) {
		double val = value.toDouble();
		bool isInteger = ceill(val) == val;
		replace = QString::number(val, 'f', isInteger ? 0 : -1);
		if (!var.suffix.isEmpty()) {
			replace += var.suffix;
		}
	} else {
		replace = value.toString();
	}

	// Round any values with a px suffix. Qt does this anyway for some properties,
	// but then will flat out break with decimals for others.
	if (replace.endsWith(u"px")) {
		QStringView replaceValue = QStringView(replace).sliced(0, replace.length() - 2);
		int val = static_cast<int>(std::roundf(static_cast<float>(replaceValue.toDouble())));
		replace = QString::number(val) + u"px";
	}

	return replace;
}

static QString PrepareQSS(const QHash<QString, OBSThemeVariable> &vars, const QStringList &contents)
{
	QString stylesheet;

	for (const QString &content : contents) {
		qsizetype offset = FindEndOfOBSMetadata(content);
		if (offset >= 0) {
			stylesheet += '\n';
			stylesheet += content.sliced(offset);
		}
	}

	/* Pre-resolve all variable values once, then substitute every `var(--name)`
	 * in a single O(N) pass instead of ~200 full-stylesheet scans (#6577). */
	QHash<QString, QString> resolved;
	resolved.reserve(vars.size());
	for (auto it = vars.cbegin(); it != vars.cend(); ++it) {
		OBSThemeVariable var(it.value());
		if (!ResolveVariable(vars, var)) {
			continue;
		}
		resolved.insert(it.value().name, FormatThemeVariableValue(vars, var));
	}

	constexpr QStringView kVarPrefix(u"var(--");
	QString out;
	out.reserve(stylesheet.size());
	qsizetype pos = 0;
	while (pos < stylesheet.size()) {
		const qsizetype idx = stylesheet.indexOf(kVarPrefix, pos);
		if (idx < 0) {
			out.append(QStringView(stylesheet).sliced(pos));
			break;
		}
		out.append(QStringView(stylesheet).sliced(pos, idx - pos));
		const qsizetype nameStart = idx + kVarPrefix.size();
		const qsizetype close = stylesheet.indexOf(u')', nameStart);
		if (close < 0) {
			out.append(QStringView(stylesheet).sliced(idx));
			break;
		}
		const QString name = stylesheet.mid(nameStart, close - nameStart);
		const auto found = resolved.constFind(name);
		if (found != resolved.cend()) {
			out.append(found.value());
			pos = close + 1;
		} else {
			out.append(kVarPrefix);
			pos = nameStart;
		}
	}

	return out;
}

static QStringList ParseFontFamilies(const QString &value)
{
	QStringList families;
	const QStringList parts = value.split(',');
	for (const QString &part : parts) {
		QString name = part.trimmed();
		const bool quoted = name.size() >= 2 && (name.front() == '\'' || name.front() == '"') &&
				    name.back() == name.front();
		if (quoted) {
			name = name.sliced(1, name.size() - 2);
		}
		if (!name.isEmpty()) {
			families << name;
		}
	}
	return families;
}

static void ApplyFontSize(QFont &font, double value, const QString &unit)
{
	if (value <= 0.0) {
		return;
	}
	if (unit == QStringLiteral("px")) {
		font.setPixelSize(static_cast<int>(std::lround(value)));
	} else {
		font.setPointSizeF(value);
	}
}

/* Takes font-family and font-size out of one rule body and applies them to
 * font. Returns true if it took either. */
static bool TakeFontDeclarations(QString &body, QFont &font)
{
	static const QRegularExpression family(QStringLiteral(R"(\s*font-family\s*:\s*([^;]+);)"));
	static const QRegularExpression size(QStringLiteral(R"(\s*font-size\s*:\s*([0-9]*\.?[0-9]+)\s*(pt|px)\s*;)"));

	bool took = false;
	const QRegularExpressionMatch familyMatch = family.match(body);
	if (familyMatch.hasMatch()) {
		const QStringList families = ParseFontFamilies(familyMatch.captured(1));
		if (!families.isEmpty()) {
			/* Clear any platform styleName (e.g. "Medium"/"Book" from
			 * qt6ct/GTK3/KDE) so Fontconfig matches the theme family cleanly. */
			font.setStyleName(QString());
			font.setFamilies(families);
		}
		body.remove(familyMatch.capturedStart(0), familyMatch.capturedLength(0));
		took = true;
	}

	const QRegularExpressionMatch sizeMatch = size.match(body);
	if (sizeMatch.hasMatch()) {
		ApplyFontSize(font, sizeMatch.captured(1).toDouble(), sizeMatch.captured(2));
		body.remove(sizeMatch.capturedStart(0), sizeMatch.capturedLength(0));
		took = true;
	}
	return took;
}

/* A font on the bare QWidget rule forces Qt's QStyleSheetStyle to detach the
 * QFont and emit a synchronous FontChange storm for every polished widget
 * (costing 300-700 ms on Windows during main-window setup). Hoist that base
 * font to QApplication::setFont(), paired with OBSProxyStyle::polish(qApp) and
 * OBSApp::notify() guards so per-class platform-theme overrides and async
 * qt6ct/KDE font updates never override it (#6080, #6891). */
static bool HoistBaseFont(QString &stylesheet, QFont &font)
{
	static const QRegularExpression rule(QStringLiteral(R"((?:^|(?<=[}/]))\s*QWidget\s*\{([^{}]*)\})"));

	bool hoisted = false;
	qsizetype from = 0;
	QRegularExpressionMatch match = rule.match(stylesheet, from);
	while (match.hasMatch()) {
		QString body = match.captured(1);
		hoisted = TakeFontDeclarations(body, font) || hoisted;
		stylesheet.replace(match.capturedStart(1), match.capturedLength(1), body);
		from = match.capturedStart(1) + body.size() + 1;
		match = rule.match(stylesheet, from);
	}

	return hoisted;
}

template<typename T> static void FillEnumMap(QHash<QString, T> &map)
{
	QMetaEnum meta = QMetaEnum::fromType<T>();

	int numKeys = meta.keyCount();
	for (int i = 0; i < numKeys; i++) {
		const char *key = meta.key(i);
		QString keyName(key);
		map[keyName.toLower()] = static_cast<T>(meta.keyToValue(key));
	}
}

static QPalette PreparePalette(const QHash<QString, OBSThemeVariable> &vars, const QPalette &defaultPalette)
{
	static QHash<QString, QPalette::ColorRole> roleMap;
	static QHash<QString, QPalette::ColorGroup> groupMap;

	if (roleMap.empty()) {
		FillEnumMap<QPalette::ColorRole>(roleMap);
	}
	if (groupMap.empty()) {
		FillEnumMap<QPalette::ColorGroup>(groupMap);
	}

	QPalette pal(defaultPalette);

	for (const OBSThemeVariable &var_ : vars) {
		if (!var_.name.startsWith("palette_")) {
			continue;
		}
		if (var_.name.count("_") < 1 || var_.name.count("_") > 2) {
			continue;
		}

		OBSThemeVariable var(var_);
		if (!ResolveVariable(vars, var) || var.type != OBSThemeVariable::Color) {
			continue;
		}

		/* Determine role and optionally group based on name.
		 * Format is: palette_<role>[_<group>] */
		QPalette::ColorRole role = QPalette::NoRole;
		QPalette::ColorGroup group = QPalette::All;

		QStringList parts = var_.name.split("_");
		if (parts.length() >= 2) {
			QString key = parts[1].toLower();
			if (!roleMap.contains(key)) {
				blog(LOG_WARNING, "Palette role \"%s\" is not valid!", QT_TO_UTF8(parts[1]));
				continue;
			}
			role = roleMap[key];
		}

		if (parts.length() == 3) {
			QString key = parts[2].toLower();
			if (!groupMap.contains(key)) {
				blog(LOG_WARNING, "Palette group \"%s\" is not valid!", QT_TO_UTF8(parts[2]));
				continue;
			}
			group = groupMap[key];
		}

		QVariant value = var.userValue.isValid() ? var.userValue : var.value;

		QColor color = value.value<QColor>().name(QColor::HexRgb);
		pal.setColor(group, role, color);
	}

	return pal;
}

static double getPaddingForDensityId(int id)
{
	double paddingValue = 4;

	if (id == -2) {
		paddingValue = 0.25;
	} else if (id == -3) {
		paddingValue = 2;
	} else if (id == -4) {
		paddingValue = 4;
	} else if (id == -5) {
		paddingValue = 6;
	}

	return paddingValue;
}

static const map<string, string> themeMigrations = {
	{"Yami", DEFAULT_THEME},
	{"Grey", "com.obsproject.Yami.Grey"},
	{"Rachni", "com.obsproject.Yami.Rachni"},
	{"Light", "com.obsproject.Yami.Light"},
	{"Dark", "com.obsproject.Yami.Classic"},
	{"Acri", "com.obsproject.Yami.Acri"},
	{"System", "com.obsproject.System"},
};

struct PreparedThemeData {
	QString themeId;
	int64_t fontScale = 0;
	int density = 0;
	bool highContrast = false;
	QStringList filenames;
	QHash<QString, OBSThemeVariable> vars;
	QString stylesheet;
	bool usesFontScale = false;
	bool usesDensity = false;
};

struct OBSApp::PrefetchedThemes {
	QHash<QString, OBSTheme> themes;
	std::optional<PreparedThemeData> prepared;
};

static QStringList BuildThemeLoadOrder(const QHash<QString, OBSTheme> &themes, const OBSTheme &theme, bool highContrast)
{
	QStringList themeIds(theme.dependencies);
	themeIds << theme.id;

	if (!highContrast) {
		return themeIds;
	}

	for (const OBSTheme &candidate : themes) {
		if (candidate.isHighContrast && candidate.parent == theme.id) {
			themeIds << candidate.id;
			break;
		}
	}

	return themeIds;
}

static void DetectAppearanceVarUsage(const QHash<QString, OBSThemeVariable> &vars, bool &usesFontScale,
				     bool &usesDensity)
{
	for (const OBSThemeVariable &var : vars) {
		if (var.type == OBSThemeVariable::Alias) {
			const QString target = var.value.toString();
			usesFontScale = usesFontScale || target == QStringLiteral("obsFontScale");
			usesDensity = usesDensity || target == QStringLiteral("obsPadding");
		} else if (var.type == OBSThemeVariable::Calc || var.type == OBSThemeVariable::Max ||
			   var.type == OBSThemeVariable::Min) {
			const QStringList tokens = var.value.toStringList();
			usesFontScale = usesFontScale || tokens.contains(QStringLiteral("obsFontScale"));
			usesDensity = usesDensity || tokens.contains(QStringLiteral("obsPadding"));
		}
	}
}

static std::optional<PreparedThemeData> PrepareThemeData(const QHash<QString, OBSTheme> &themes, const OBSTheme &theme,
							 int64_t fontScaleValue, int density, bool highContrast)
{
	PreparedThemeData result;
	result.themeId = theme.id;
	result.fontScale = fontScaleValue;
	result.density = density;
	result.highContrast = highContrast;

	/* Inject Appearance settings into theme vars */
	OBSThemeVariable fontScale;
	fontScale.name = "obsFontScale";
	fontScale.type = OBSThemeVariable::Number;
	fontScale.value = QVariant::fromValue(fontScaleValue);

	OBSThemeVariable padding;
	padding.name = "obsPadding";
	padding.type = OBSThemeVariable::Number;
	padding.value = QVariant::fromValue(getPaddingForDensityId(density));

	result.vars[fontScale.name] = std::move(fontScale);
	result.vars[padding.name] = std::move(padding);

	QStringList contents;
	const QStringList themeIds = BuildThemeLoadOrder(themes, theme, highContrast);
	for (const QString &themeId : themeIds) {
		const auto it = themes.constFind(themeId);
		if (it == themes.cend()) {
			return std::nullopt;
		}
		QFile file(it.value().location);
		result.filenames << file.fileName();

		if (!file.open(QIODeviceBase::ReadOnly)) {
			return std::nullopt;
		}
		const QByteArray content = file.readAll();
		for (OBSThemeVariable &var : ParseThemeVariables(content)) {
			result.vars[var.name] = std::move(var);
		}
		contents.emplaceBack(QString::fromUtf8(content));
	}

	DetectAppearanceVarUsage(result.vars, result.usesFontScale, result.usesDensity);
	result.stylesheet = PrepareQSS(result.vars, contents);
	return result;
}

static std::optional<std::string> LookupMigratedThemeId(config_t *userConfig)
{
	if (!config_has_user_value(userConfig, "General", "CurrentTheme3") ||
	    config_has_user_value(userConfig, "Appearance", "Theme")) {
		return std::nullopt;
	}
	const char *old = config_get_string(userConfig, "General", "CurrentTheme3");
	if (!old) {
		return std::nullopt;
	}
	const auto it = themeMigrations.find(old);
	if (it == themeMigrations.end()) {
		return std::nullopt;
	}
	return it->second;
}

void OBSApp::PrefetchThemes()
{
	string installThemeDir;
	GetDataFilePath("themes/", installThemeDir);
	const string userThemeDir = userConfigLocation.u8string() + "/" OBS_CONFIG_DIRECTORY "/themes";

	QString configuredTheme = config_get_string(userConfig, "Appearance", "Theme");
	if (const auto migrated = LookupMigratedThemeId(userConfig)) {
		configuredTheme = QString::fromStdString(*migrated);
	}
	const QString fallbackTheme = GetPlatformFallbackTheme(DEFAULT_THEME);
	const int64_t fontScale = config_get_int(userConfig, "Appearance", "FontScale");
	const int density = static_cast<int>(config_get_int(userConfig, "Appearance", "Density"));
	const bool highContrast = HighContrastEnabled();

	try {
		themePrefetchFuture = std::async(std::launch::async, [installThemeDir = std::move(installThemeDir),
								      userThemeDir, configuredTheme, fallbackTheme,
								      fontScale, density, highContrast]() {
			auto out = std::make_shared<PrefetchedThemes>();
			out->themes = DiscoverThemes(installThemeDir, userThemeDir);

			QString targetId = configuredTheme;
			if (targetId.isEmpty() || !out->themes.contains(targetId)) {
				targetId = fallbackTheme;
			}
			const auto it = out->themes.constFind(targetId);
			if (it != out->themes.cend()) {
				out->prepared =
					PrepareThemeData(out->themes, it.value(), fontScale, density, highContrast);
			}
			return out;
		});
	} catch (const std::system_error &err) {
		blog(LOG_WARNING, "Theme prefetch thread could not start (%s); falling back to synchronous discovery",
		     err.what());
	}
}

void OBSApp::FindThemes()
{
	if (themePrefetchFuture.valid()) {
		prefetchedThemes = themePrefetchFuture.get();
		if (prefetchedThemes) {
			themes = std::move(prefetchedThemes->themes);
			return;
		}
	}

	string installThemeDir;
	GetDataFilePath("themes/", installThemeDir);
	const string userThemeDir = userConfigLocation.u8string() + "/" OBS_CONFIG_DIRECTORY "/themes";
	themes = DiscoverThemes(installThemeDir, userThemeDir);
}

void OBSApp::PropagateHoistedBaseFont(bool clearCachedSheetFont)
{
	QEvent fontChange(QEvent::ApplicationFontChange);
	const QWidgetList rawWidgets = QApplication::allWidgets();
	QList<QPointer<QWidget>> widgets;
	widgets.reserve(rawWidgets.size());
	for (QWidget *w : rawWidgets) {
		widgets.emplace_back(w);
	}
	for (const QPointer<QWidget> &w : std::as_const(widgets)) {
		if (!w) {
			continue;
		}
		if (clearCachedSheetFont && w->property("_q_styleSheetWidgetFont").isValid()) {
			w->setProperty("_q_styleSheetWidgetFont", QVariant());
		}
		if (w) {
			QCoreApplication::sendEvent(w.data(), &fontChange);
		}
	}
}

OBSTheme *OBSApp::GetTheme(const QString &name)
{
	if (!themes.contains(name)) {
		return nullptr;
	}

	return &themes[name];
}

bool OBSApp::SetTheme(const QString &name)
{
	OBSTheme *theme = GetTheme(name);
	if (!theme) {
		return false;
	}

	const int64_t fontScaleValue = config_get_int(App()->GetUserConfig(), "Appearance", "FontScale");
	const int density = static_cast<int>(config_get_int(App()->GetUserConfig(), "Appearance", "Density"));
	const bool highContrast = HighContrastEnabled();

	std::optional<PreparedThemeData> prepared;
	if (prefetchedThemes && prefetchedThemes->prepared && prefetchedThemes->prepared->themeId == theme->id &&
	    prefetchedThemes->prepared->fontScale == fontScaleValue && prefetchedThemes->prepared->density == density &&
	    prefetchedThemes->prepared->highContrast == highContrast) {
		prepared = std::move(prefetchedThemes->prepared);
	}
	prefetchedThemes.reset();

	if (!prepared) {
		prepared = PrepareThemeData(themes, *theme, fontScaleValue, density, highContrast);
		if (!prepared) {
			return false;
		}
	}

	if (themeWatcher && themeWatcher->files().size() > 0) {
		themeWatcher->blockSignals(true);
		themeWatcher->removePaths(themeWatcher->files());
	}

	QFont baseFont(defaultFont);
	const bool hoisted = HoistBaseFont(prepared->stylesheet, baseFont);
	const QPalette palette = PreparePalette(prepared->vars, defaultPalette);

	{
		struct ReentryGuard {
			bool &flag;
			explicit ReentryGuard(bool &f) : flag(f) { flag = true; }
			~ReentryGuard() { flag = false; }
		} guard(applyingHoistedFont);

		if (hoisted) {
			hoistedBaseFont = baseFont;
		} else {
			hoistedBaseFont.reset();
		}
		if (themeProxyStyle) {
			themeProxyStyle->setHoistedBaseFont(hoistedBaseFont);
		}

		if (!styleSheet().isEmpty()) {
			setStyleSheet("");
		}
		currentTheme = theme;
		currentTheme->usesFontScale = prepared->usesFontScale;
		currentTheme->usesDensity = prepared->usesDensity;

		setFont(baseFont);
		PropagateHoistedBaseFont(true);
		setPalette(palette);
		setStyleSheet(prepared->stylesheet);
	}

#ifdef _DEBUG
	/* Write resulting QSS to file in config dir "themes" folder. */
	string filename(OBS_CONFIG_DIRECTORY "/themes/");
	filename += theme->id.toStdString();
	filename += ".out";

	filesystem::path debugOut;
	char configPath[512];
	if (GetAppConfigPath(configPath, sizeof(configPath), filename.c_str())) {
		debugOut = absolute(filesystem::u8path(configPath));
		filesystem::create_directories(debugOut.parent_path());
	}

	QFile debugFile(debugOut);
	if (debugFile.open(QIODeviceBase::WriteOnly)) {
		debugFile.write(prepared->stylesheet.toUtf8());
		debugFile.flush();
	}
#endif

	ApplyPlatformThemeDarkMode(theme->isDark);

	emit StyleChanged();

	if (themeWatcher) {
		themeWatcher->addPaths(prepared->filenames);
		/* Give it 250 ms before re-enabling the watcher to prevent too
		 * many reloads when edited with an auto-saving IDE. */
		QTimer::singleShot(250, this, [&] { themeWatcher->blockSignals(false); });
	}

	return true;
}

void OBSApp::themeFileChanged(const QString &path)
{
	blog(LOG_INFO, "Theme file \"%s\" changed, reloading...", QT_TO_UTF8(path));
	SetTheme(currentTheme->id);
}

bool OBSApp::InitTheme()
{
	defaultPalette = palette();
	defaultFont = font();
	QStyle *platformStyle = CreatePlatformThemeStyle();
	themeProxyStyle = qobject_cast<OBSProxyStyle *>(platformStyle);
	setStyle(platformStyle);

	/* Set search paths for custom 'theme:' URI prefix */
	string searchDir;
	if (GetDataFilePath("themes", searchDir)) {
		auto installSearchDir = filesystem::u8path(searchDir);
		QDir::addSearchPath("theme", absolute(installSearchDir));
	}

	char userDir[512];
	if (GetAppConfigPath(userDir, sizeof(userDir), OBS_CONFIG_DIRECTORY "/themes")) {
		auto configSearchDir = filesystem::u8path(userDir);
		QDir::addSearchPath("theme", absolute(configSearchDir));
	}

	/* Load list of themes and read their metadata */
	FindThemes();

	/* Migrate old theme config key */
	if (const auto migrated = LookupMigratedThemeId(userConfig)) {
		config_set_string(userConfig, "Appearance", "Theme", migrated->c_str());
	}

	QString themeName = config_get_string(userConfig, "Appearance", "Theme");

	if (themeName.isEmpty() || !GetTheme(themeName)) {
		if (!themeName.isEmpty()) {
			blog(LOG_WARNING,
			     "Loading theme \"%s\" failed, falling back to "
			     "default theme (\"%s\").",
			     QT_TO_UTF8(themeName), DEFAULT_THEME);
		}
		themeName = GetPlatformFallbackTheme(DEFAULT_THEME);
	}

	if (config_get_bool(userConfig, "Appearance", "AutoReload")) {
		if (themeWatcher) {
			themeWatcher->deleteLater();
		}

		// Set up Qt file watcher to automatically reload themes.
		themeWatcher = new QFileSystemWatcher(this);
		connect(themeWatcher, &QFileSystemWatcher::fileChanged, this, &OBSApp::themeFileChanged);
	}

	if (!SetTheme(themeName)) {
		blog(LOG_ERROR,
		     "Loading default theme \"%s\" failed, falling back to "
		     "system theme as last resort.",
		     QT_TO_UTF8(themeName));
		return SetTheme("com.obsproject.System");
	}

	return true;
}
