// Names that hide other names, each with what MSVC says about it (#7804).
// `C44xx` marks a line MSVC 19.5x warns on at /W4 /permissive- /std:c++20,
// `ok` one it accepts. ci/test_linux_qt_frontend_shadow.py compiles this with
// GCC's -Wshadow and expects ci/linux_qt_frontend_shadow.py to agree.
// Not part of any build.
#include <string>
#include <utility>

class Base {
	int data = 0;

protected:
	int prot = 0;
};

class Widget : public Base {
public:
	int own = 0;
	std::string uuid;
	static int shared;

	explicit Widget(int data);
	Widget(int own, char) : own(own) {} // ok: constructor parameter
	Widget(long);
	~Widget();
	int width() { return 1; }
	static int still(int own) { return own; } // ok: no object, nothing hidden
	int inlined(int own) { return own; } // C4458: parameter
	int method(int z);
	int lambdas(int z);
	int inits = [](int data) { return data; }(1); // C4458: lambda parameter, inherited
	struct Nested {
		int hides(int later) { return later; } // C4458: member declared below
		int later = 0;
	};
};

int Widget::shared = 0;
int hidden_global = 0;

Widget::Widget(int data) // ok: constructor parameter, inherited
{
	own = data;
}

Widget::Widget(long)
{
	int own = 1; // C4458: constructor local
	for (int prot = 0; prot < 1; prot++) { // C4458: constructor loop local
		own += prot;
	}
	shared = own;
}

Widget::~Widget()
{
	int data = 2; // C4458: destructor local
	own = data;
}

int Widget::method(int z)
{
	int data = 1; // C4458: ordinary local
	int width = 2; // ok: hides a member function
	auto [own, prot] = std::pair<int, int>(1, 2); // C4458: structured binding
	static int shared = 1; // C4458: static member
	int hidden_global = 3; // C4459
	{
		int width = z; // C4456
		int z = width; // C4457
		data += z;
	}
	typedef struct pair {
		int first;
	} pair; // ok: repeats the struct's tag
	try {
		throw pair{1};
	} catch (const pair &own) { // ok: catch clause
		data += own.first;
	}
	return data + width + own + prot + shared + hidden_global;
}

int Widget::lambdas(int z)
{
	const char *text = "([{"; // brackets in a literal and a comment: ([{
	auto redo = [z](const std::string &data) { return int(data.size()) + z; }; // C4458: #7775
	auto plain = [](int prot) { return prot; }; // C4458: lambda parameter, inherited
	auto nested = []() { return [](int data) { return data; }(1); }; // C4458: nested lambda
	auto statics = [](int shared) { return shared; }; // C4458: lambda parameter, static member
	auto undo = [](const std::string &uuid) { return int(uuid.size()); }; // ok: lambda parameter, own member
	auto captures = [this](int own) { return own + int(uuid.size()); }; // ok: lambda parameter, own member
	auto body = []() { int data = 1; return data; }; // ok: lambda local
	auto check = [z]() { if (int own = z) { return own; } return 0; }; // ok: lambda local
	auto outer = [](int z) { return z; }; // ok: hides a name outside the lambda
	return redo(text) + plain(1) + nested() + statics(1) + undo("") + captures(1) + body() + check() + outer(1);
}

int main()
{
	Widget widget(1);
	Widget::Nested nested;
	return widget.method(1) + widget.lambdas(1) + widget.inlined(1) + Widget::still(1) + widget.width() +
	       nested.hides(1);
}
