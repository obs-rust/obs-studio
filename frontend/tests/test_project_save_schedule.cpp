#include "../utility/ProjectSaveSchedule.hpp"

#include <cstdio>

static int failures;

static void check(bool condition, const char *what)
{
	if (!condition) {
		std::fprintf(stderr, "FAIL: %s\n", what);
		failures++;
	}
}

/* OBSBasic's use of the schedule, with a clock and a single-shot timer. */
struct Window {
	ProjectSaveSchedule schedule;
	bool savingDisabled = false;
	int now = 0;
	int expires = -1;
	int saves = 0;
	int lastSave = -1;

	void save()
	{
		saves++;
		lastSave = now;
	}

	void startTimer() { expires = now + ProjectSaveSchedule::kDelayMs; }

	void saveProject()
	{
		if (schedule.Request(savingDisabled)) {
			startTimer();
		}
	}

	void saveProjectNow()
	{
		if (schedule.SaveNow(savingDisabled)) {
			expires = -1;
			save();
		}
	}

	void advanceTo(int time)
	{
		for (; now < time; now++) {
			if (expires < 0 || now < expires) {
				continue;
			}
			expires = -1;
			switch (schedule.Expired(savingDisabled)) {
			case ProjectSaveSchedule::Action::Save:
				save();
				break;
			case ProjectSaveSchedule::Action::Wait:
				startTimer();
				break;
			case ProjectSaveSchedule::Action::None:
				break;
			}
		}
	}
};

int main()
{
	{
		Window w;
		for (int i = 0; i < 10; i++) {
			w.saveProject();
			w.advanceTo(w.now + 50);
		}
		w.advanceTo(5000);
		std::printf("10 changes 50 ms apart: %d save(s)\n", w.saves);
		check(w.saves == 1, "10 changes within the delay are one save");
		check(w.expires < 0, "no timer is left without a change");
	}
	{
		Window w;
		w.saveProject();
		w.advanceTo(400);
		w.saveProject();
		w.advanceTo(550);
		check(w.saves == 1 && w.lastSave <= 500, "a later change does not put the save off");
		for (; w.now < 10000;) {
			w.saveProject();
			w.advanceTo(w.now + 10);
		}
		check(w.saves >= 19 && w.saves <= 21, "changes without a pause are saved twice per second");
	}
	{
		Window w;
		w.saveProject();
		w.advanceTo(100);
		w.saveProjectNow();
		check(w.saves == 1 && w.lastSave == 100, "SaveProjectNow saves at once");
		w.advanceTo(5000);
		check(w.saves == 1, "SaveProjectNow covers the waiting save");
		w.saveProject();
		w.advanceTo(10000);
		check(w.saves == 2, "a change after SaveProjectNow is saved");
	}
	{
		Window w;
		w.saveProject();
		w.savingDisabled = true;
		w.saveProjectNow();
		w.advanceTo(3000);
		check(w.saves == 0, "nothing is saved while saving is disabled");
		w.savingDisabled = false;
		w.advanceTo(4000);
		check(w.saves == 1, "a change from before saving was disabled is saved afterwards");
	}
	{
		Window w;
		w.savingDisabled = true;
		w.saveProject();
		w.advanceTo(1000);
		w.savingDisabled = false;
		w.advanceTo(5000);
		check(w.saves == 0, "a change while saving is disabled does not count");
	}

	if (failures) {
		std::fprintf(stderr, "%d failure(s)\n", failures);
		return 1;
	}
	std::puts("test_project_save_schedule: ok");
	return 0;
}
