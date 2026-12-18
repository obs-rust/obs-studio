/* Test-only oracle host for libobs/util/windows/device-enum.c.h (#7145):
 * the graphics device enumeration over a fake DXGI factory and its fake
 * adapters. Two translation units include this header:
 * device_enum_windows.c holds the fakes, the driver and the file under test,
 * and device_enum_adapter_windows.c compiles the adapter
 * (libobs/util/windows/device-enum-adapter.c.h) the hybrid keeps.
 *
 * The real COM types from <dxgi.h> are used throughout: the fakes install
 * their own vtables in real IDXGIFactory1 and IDXGIAdapter1 objects, so the
 * file's EnumAdapters1/GetDesc/Release calls need no renaming. Only
 * CreateDXGIFactory1() (declared dllimport by <dxgi.h>) and the file's own
 * function are renamed, after the precompiled header declared them.
 *
 * The adapter's device_enum_* step names are not renamed: both translation
 * units share them, the reference calling what the adapter defines.
 * Windows-only. */
#pragma once

#include <stddef.h>
#include <stdint.h>

#include "build/libobs-ported-device-enum.pch.h"
/* dxguid's IID_IDXGIFactory1 is a link-time symbol; the fake defines its own
 * so the oracle needs no dxguid. */
#define IID_IDXGIFactory1 oracle_device_enum_iid_factory
extern const IID oracle_device_enum_iid_factory;

/* The declaration of CreateDXGIFactory1() above has __declspec(dllimport); a
 * definition cannot, so the fake is declared here under a new name and the
 * call sites in the reference and the adapter see the macro. */
#define CreateDXGIFactory1 oracle_device_enum_create_dxgi_factory
HRESULT WINAPI oracle_device_enum_create_dxgi_factory(REFIID riid, void **factory);

/* The file under test's function, renamed only now so the oracle can link
 * it next to the Rust shim's symbol of the same name. */
#define enum_graphics_device_luids oracle_device_enum_reference
void oracle_device_enum_reference(device_luid_cb device_luid, void *param);

/* The trace the fakes and the callback leave behind. */
void oracle_device_enum_trace(const char *event);
size_t oracle_device_enum_trace_len(void);
const char *oracle_device_enum_trace_at(size_t index);

/* ---- the driver ----------------------------------------------------- */

/* Arms the fakes for one scenario (no call is made). */
void oracle_device_enum_arm(int scenario);
/* Runs the unmodified reference over the armed fakes. */
void oracle_device_enum_original(void);
/* Arms and runs the reference, for a one-shot caller. */
void oracle_device_enum_run(int scenario);

/* 1 when the reference's factory creation succeeded, 0 otherwise. */
int oracle_device_enum_result(void);
/* 1 when the reference released its factory, 0 otherwise. */
int oracle_device_enum_factory_released(void);

/* One scenario per branch of the enumeration. */
enum oracle_device_enum_scenario {
	ORACLE_DEVICE_ENUM_FACTORY_FAILS = 0,
	ORACLE_DEVICE_ENUM_NO_ADAPTERS = 1,
	ORACLE_DEVICE_ENUM_ONE_ADAPTER = 2,
	ORACLE_DEVICE_ENUM_STOPS_AT_SECOND = 3,
	ORACLE_DEVICE_ENUM_SKIPS_FAILED_DESC = 4,
	ORACLE_DEVICE_ENUM_SKIPS_THEN_STOPS = 5,
	ORACLE_DEVICE_ENUM_EVERY_ADAPTER = 6,
	ORACLE_DEVICE_ENUM_ALL_DESCS_FAIL = 7,
	ORACLE_DEVICE_ENUM_SCENARIO_COUNT = 8,
};
