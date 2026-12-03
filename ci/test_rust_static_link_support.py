#!/usr/bin/env -S uv run --script
"""Exercise the standalone Rust-static support contract with real native links."""

from pathlib import Path
import json
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
HELPER = ROOT / "test/cmocka/rust-static-link-support.cmake"


@unittest.skipUnless(shutil.which("cmake") and shutil.which("cc"), "requires CMake and C compiler")
class RustStaticLinkSupport(unittest.TestCase):
    def test_independent_cmake_inherits_physical_windows_sources(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            manifest = source / "test/cmocka/build/rust-static-support.json"
            manifest.parent.mkdir(parents=True)
            manifest.write_text(json.dumps({"sources": ["common.c"], "platform_sources": {
                "OS_WINDOWS": ["windows.c"], "UNIX": ["posix.c"]}}))
            for name, body in {
                "common.c": "int common_support(void) { return 0; }\n",
                "rust.c": "int rust_support(void) { return 0; }\n",
                "windows.c": "int platform_value(void) { return 13; }\n",
                "posix.c": "int platform_value(void) { return 27; }\n",
                "main.c": "int platform_value(void); int main(void) { return platform_value() != 13; }\n",
            }.items():
                (source / name).write_text(body)
            (source / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\nproject(independent_support C)\n"
                "set(MSVC TRUE)\nset(WIN32 TRUE)\nset(UNIX FALSE)\nunset(OS_WINDOWS)\n"
                "add_library(libobs_rust-static STATIC rust.c)\n"
                "add_library(caption INTERFACE)\nadd_library(OBS::caption ALIAS caption)\n"
                "add_library(uthash INTERFACE)\nadd_library(Uthash::Uthash ALIAS uthash)\n"
                "add_library(host_owner INTERFACE)\nadd_executable(consumer main.c)\n"
                "target_link_libraries(consumer PRIVATE libobs_rust-static)\n"
                f'include("{HELPER.as_posix()}")\n'
                'obs_add_rust_static_support("${CMAKE_CURRENT_SOURCE_DIR}" host_owner)\n'
            )
            build = source / "build"
            self.run_command(["cmake", "-S", str(source), "-B", str(build)])
            self.run_command(["cmake", "--build", str(build), "--target", "consumer"])
            self.run_command([str(build / "consumer")])

    def test_shared_consumer_transitive_host_and_static_allocator(self):
        self.check_fixture(False)

    def test_allocator_member_is_selected_before_shared_import_provider(self):
        self.check_fixture(True)

    def test_non_msvc_preserves_declared_shared_binding(self):
        self.check_fixture(False, False)

    def test_non_msvc_preserves_declared_static_binding(self):
        self.check_fixture(False, False, True)

    @unittest.skipUnless(shutil.which("ld.lld"), "requires ld.lld on ELF")
    def test_non_msvc_discards_dead_archive_siblings_shadowing_dso(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            for name, body in {
                "dso.c": "int dead_sibling(void) { return 42; }\nint dso_only(void) { return 7; }\n",
                "rust.c": (
                    "extern int missing_private_seam(void);\n"
                    "int live_entry(void) { return 11; }\n"
                    "int dead_sibling(void) { return missing_private_seam(); }\n"
                ),
                "support.c": "int unused_support(void) { return 0; }\n",
                "main.c": (
                    "int live_entry(void); int dso_only(void);\n"
                    "int main(void) { return (live_entry() == 11 && dso_only() == 7) ? 0 : 1; }\n"
                ),
            }.items():
                (source / name).write_text(body)
            (source / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\nproject(elf_dead_sibling C)\n"
                "set(MSVC FALSE)\n"
                "add_library(imported_obs SHARED dso.c)\n"
                "add_library(OBS::libobs ALIAS imported_obs)\n"
                "add_library(libobs_rust-static STATIC rust.c)\n"
                "target_compile_options(libobs_rust-static PRIVATE -ffunction-sections -fdata-sections)\n"
                "add_library(support STATIC support.c)\n"
                "add_executable(consumer main.c)\n"
                "target_link_libraries(consumer PRIVATE libobs_rust-static OBS::libobs)\n"
                f'include("{HELPER.as_posix()}")\n'
                "obs_rust_static_consumers(support missing_owner)\n"
            )
            build = source / "build"
            self.run_command(["cmake", "-S", str(source), "-B", str(build)])
            self.run_command(["cmake", "--build", str(build), "--target", "consumer"])
            self.run_command([str(build / "consumer")])

    @unittest.skipUnless(shutil.which("nm") and shutil.which("objcopy"), "requires nm and objcopy on ELF")
    def test_non_msvc_dso_first_keeps_live_public_calls_on_dso(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            for name, body in {
                "dso.c": "int public_obs_api(void) { return 100; }\n",
                "rust.c": (
                    "extern int missing_private_seam(void);\n"
                    "int private_rust_shim(void) { return 11; }\n"
                    "int public_obs_api(void) { return missing_private_seam(); }\n"
                ),
                "support.c": "int unused_support(void) { return 0; }\n",
                "main.c": (
                    "int private_rust_shim(void); int public_obs_api(void);\n"
                    "int main(void) { return (private_rust_shim() == 11 && public_obs_api() == 100) ? 0 : 1; }\n"
                ),
            }.items():
                (source / name).write_text(body)
            (source / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\nproject(elf_dso_first C)\n"
                "set(MSVC FALSE)\n"
                "add_library(imported_obs SHARED dso.c)\n"
                "add_library(OBS::libobs ALIAS imported_obs)\n"
                "add_library(libobs_rust-static STATIC rust.c)\n"
                "target_compile_options(libobs_rust-static PRIVATE -ffunction-sections -fdata-sections)\n"
                "add_library(support STATIC support.c)\n"
                "add_executable(consumer main.c)\n"
                "target_link_libraries(consumer PRIVATE OBS::libobs libobs_rust-static)\n"
                f'include("{HELPER.as_posix()}")\n'
                "obs_rust_static_consumers(support missing_owner)\n"
            )
            build = source / "build"
            self.run_command(["cmake", "-S", str(source), "-B", str(build)])
            self.run_command(["cmake", "--build", str(build), "--target", "consumer"])
            self.run_command([str(build / "consumer")])

    def test_isolated_recording_fixture_selects_only_needed_support(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            for name, body in {
                "main.c": "int rust_entry(void); int main(void) { return rust_entry() != 22; }\n",
                "rust.c": "int adapter_value(void); int rust_entry(void) { return adapter_value(); }\n",
                "fallback.c": "int adapter_value(void) { return 99; }\n",
                "recording-link-support.c": "int adapter_value(void) { return 22; }\n",
                "unused-link-support.c": "int unavailable(void); int unused_adapter(void) { return unavailable(); }\n",
            }.items():
                (source / name).write_text(body)
            (source / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\nproject(isolated_recording C)\n"
                "set(MSVC FALSE)\n"
                "add_library(libobs_rust-static STATIC rust.c)\n"
                "add_library(support STATIC fallback.c)\n"
                # The root project reads fragments before creating graph targets.
                f'include("{(ROOT / "test/cmocka/tests.d/test_texture_file_data_steps.cmake").as_posix()}")\n'
                "add_executable(test_texture_file_data_steps_rust main.c recording-link-support.c unused-link-support.c)\n"
                "target_link_libraries(test_texture_file_data_steps_rust PRIVATE libobs_rust-static)\n"
                f'include("{HELPER.as_posix()}")\n'
                "obs_rust_static_consumers(support missing_owner)\n"
            )
            build = source / "build"
            self.run_command(["cmake", "-S", str(source), "-B", str(build)])
            self.run_command(["cmake", "--build", str(build)])
            self.run_command([str(build / "test_texture_file_data_steps_rust")])

    def test_real_logger_members_preserve_fixture_owned_guards(self):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            (source / "build").mkdir()
            (source / "build/libobs-util.pch.h").write_text(
                "#include <stdarg.h>\n#include <stdio.h>\n#include <stdlib.h>\n"
                "typedef void (*log_handler_t)(int, const char *, va_list, void *);\n"
                "#define LOG_DEBUG 100\n#define LOG_INFO 200\n#define LOG_WARNING 300\n#define LOG_ERROR 400\n"
                "#define UNUSED_PARAMETER(x) (void)(x)\n#define OBS_NORETURN _Noreturn\n"
            )
            manifest = json.loads((ROOT / "test/cmocka/build/rust-static-support.json").read_text())
            objects = []
            for member in manifest["sources"]:
                if not Path(member).name.startswith("base-"):
                    continue
                output = source / (Path(member).stem + ".o")
                self.run_command(["cc", "-std=c11", "-I", str(source), "-I", str(ROOT),
                                  "-c", str(ROOT / member), "-o", str(output)])
                objects.append(str(output))
            archive = source / "support.a"
            self.run_command(["ar", "rcs", str(archive), *objects])
            main = source / "main.c"
            main.write_text(
                '#include "build/libobs-util.pch.h"\n#include <string.h>\n'
                "static int calls, guards;\n"
                "static void handler(int level, const char *fmt, va_list args, void *p) "
                "{ (void)level; (void)fmt; (void)args; (void)p; ++calls; }\n"
                "void base_get_log_handler(log_handler_t *h, void **p) { *h = handler; *p = NULL; }\n"
                "int base_begin_crash(void (**h)(const char *, va_list, void *), void **p, int *d) "
                "{ (void)h; (void)p; *d = 1; return 0; }\n"
                "void blogva(int, const char *, va_list);\n"
                "void base_log_literal(log_handler_t, void *, int, const char *);\n"
                "log_handler_t base_default_log_handler(void);\n"
                "#ifdef FIXTURE_GUARDS\n"
                "void blog(int level, const char *fmt, ...) { (void)level; (void)fmt; ++guards; }\n"
                "_Noreturn void bcrash(const char *fmt, ...) { (void)fmt; exit(77); }\n"
                "#else\nvoid blog(int, const char *, ...);\n_Noreturn void bcrash(const char *, ...);\n#endif\n"
                "static void forward(const char *fmt, ...) "
                "{ va_list args; va_start(args, fmt); blogva(100, fmt, args); va_end(args); }\n"
                "int main(int argc, char **argv) { (void)argv; if (argc > 1) bcrash(\"guard\"); "
                "forward(\"log\"); base_log_literal(handler, NULL, 100, \"literal\"); "
                "blog(100, \"public\"); if (!base_default_log_handler()) return 1;\n"
                "#ifdef FIXTURE_GUARDS\nreturn calls != 2 || guards != 1;\n"
                "#else\nreturn calls != 3;\n#endif\n}\n"
            )
            for guarded in (False, True):
                executable = source / ("guarded" if guarded else "real")
                self.run_command(["cc", "-std=c11", *(["-DFIXTURE_GUARDS"] if guarded else []),
                                  str(main), str(archive), "-o", str(executable)])
                self.run_command([str(executable)])
                result = subprocess.run([str(executable), "crash"], capture_output=True, timeout=10)
                self.assertEqual(result.returncode, 77 if guarded else 0, result.stderr)

    def check_fixture(self, baseline_host, msvc=True, rust_first=False):
        with tempfile.TemporaryDirectory() as directory:
            source = Path(directory)
            files = {
                "main.c": "int rust_entry(void); int bmalloc(void); int main(void) { return rust_entry() != "
                + ("18 || bmalloc() != 7" if msvc else "17 || bmalloc() != 7" if rust_first else "110 || bmalloc() != 100") + "; }\n",
                "rust.c": "int private_adapter(void); int error_data_add(void); int rust_entry(void) { return error_data_add() + private_adapter(); }\n",
                "allocator.c": "int bmalloc(void) { return 7; } int error_data_add(void) { return bmalloc(); }\n",
                "import.c": "int bmalloc(void) { return 100; } int error_data_add(void) { return bmalloc(); }\n",
                "adapter.c": "int host_value(void); int rust_callback(void); int private_adapter(void) { return host_value() + rust_callback(); }\n",
                "callback.c": ("int rust_callback(void) { return 0; }\n" if msvc else
                               "int private_callback_adapter(void); int rust_callback(void) { return private_callback_adapter(); }\n"),
                "callback-adapter.c": "int rust_leaf(void); int private_callback_adapter(void) { return rust_leaf(); }\n",
                "leaf.c": "int rust_leaf(void) { return 0; }\n",
                "unused.c": "int unavailable(void); int unused_adapter(void) { return unavailable(); }\n",
                "host.c": "int host_value(void) { return 10; }\n",
                "eager-link-support.c": "int unavailable(void); int unused_eager_adapter(void) { return unavailable(); }\n",
                "fixture-link-support.c": "int host_value(void); int private_adapter(void) { return host_value() + 1; }\n",
                "reference-link-support.c": "int bmalloc(void); int dll_counter(void) { return bmalloc(); }\n",
            }
            for name, content in files.items():
                (source / name).write_text(content)
            (source / "CMakeLists.txt").write_text(
                "cmake_minimum_required(VERSION 3.28)\nproject(rust_support C)\n"
                # Model the MSVC import boundary with host-linkable providers.
                + f"set(MSVC {'TRUE' if msvc else 'FALSE'})\n"
                +
                "add_library(host SHARED host.c)\n"
                "add_library(host_owner INTERFACE)\n"
                'target_link_libraries(host_owner INTERFACE host "$<$<TARGET_EXISTS:Optional::Host>:Optional::Host>")\n'
                "add_library(libobs_rust-static STATIC rust.c allocator.c callback.c leaf.c)\n"
                "add_library(imported_obs SHARED import.c)\n"
                "add_library(OBS::libobs ALIAS imported_obs)\n"
                "add_library(support STATIC adapter.c callback-adapter.c unused.c)\n"
                + ("target_link_libraries(support PRIVATE host_owner)\n" if baseline_host else "")
                +
                "add_library(indirect INTERFACE)\n"
                "target_link_libraries(indirect INTERFACE libobs_rust-static)\n"
                "foreach(name IN ITEMS direct direct_copy indirect_consumer conditional_consumer)\n"
                "  add_executable(${name} main.c)\n"
                + ("  target_sources(${name} PRIVATE eager-link-support.c fixture-link-support.c)\n" if msvc else "")
                + ("  target_link_libraries(${name} PRIVATE libobs_rust-static OBS::libobs)\n" if rust_first else
                   "  target_link_libraries(${name} PRIVATE OBS::libobs)\n") +
                "endforeach()\n"
                "target_link_libraries(direct PRIVATE libobs_rust-static)\n"
                "target_link_libraries(direct_copy PRIVATE libobs_rust-static)\n"
                "target_link_libraries(indirect_consumer PRIVATE indirect)\n"
                'target_link_libraries(conditional_consumer PRIVATE "$<$<BOOL:ON>:indirect>")\n'
                "file(WRITE ${CMAKE_CURRENT_BINARY_DIR}/reference.c \"int dll_counter(void); int main(void) { return dll_counter() != 100; }\\n\")\n"
                "add_executable(reference ${CMAKE_CURRENT_BINARY_DIR}/reference.c reference-link-support.c)\n"
                'target_link_libraries(reference PRIVATE OBS::libobs "$<$<BOOL:OFF>:libobs_rust-static>")\n'
                f'include("{HELPER.as_posix()}" OPTIONAL)\n'
                f'include("{(ROOT / "test/cmocka/shared-link-support.cmake").as_posix()}")\n'
                'cmake_language(DEFER CALL obs_share_test_link_support)\n'
                "if(COMMAND obs_rust_static_consumers)\n"
                "  obs_rust_static_consumers(support host_owner)\n"
                "else()\n"
                # Baseline models the old per-target archive with no host interface.
                "  target_link_libraries(direct PRIVATE support)\n"
                "  target_link_libraries(indirect_consumer PRIVATE support)\n"
                "endif()\n"
                'file(GENERATE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/reference-links.txt" CONTENT "$<TARGET_GENEX_EVAL:reference,$<TARGET_PROPERTY:reference,LINK_LIBRARIES>>")\n'
                'if(MSVC)\n'
                'foreach(name IN ITEMS direct direct_copy indirect_consumer conditional_consumer)\n'
                '  file(GENERATE OUTPUT "${CMAKE_CURRENT_BINARY_DIR}/${name}-links.txt" CONTENT "$<TARGET_GENEX_EVAL:${name},$<TARGET_PROPERTY:${name},LINK_LIBRARIES>>")\n'
                'endforeach()\n'
                'endif()\n'
            )
            build = source / "build"
            self.run_command(["cmake", "-S", str(source), "-B", str(build)])
            reference_links = (build / "reference-links.txt").read_text()
            self.assertNotIn("libobs_rust-static", reference_links)
            self.assertNotIn("support", reference_links)
            targets = ("direct",) if baseline_host else ("direct", "direct_copy", "indirect_consumer", "conditional_consumer")
            self.run_command(["cmake", "--build", str(build), "--parallel", "2", "--target", "reference", *targets])
            self.run_command([str(build / "reference")])
            for name in targets:
                self.run_command([str(build / name)])
                if msvc:
                    links = (build / f"{name}-links.txt").read_text().split(";")
                    self.assertEqual(links[:3], ["libobs_rust-static", f"{name}-rust-static-support", "support"])
                    self.assertNotIn("OBS::libobs", links,
                                     "standalone MSVC Rust must not mix its objects with the full OBS import provider")

    def run_command(self, command):
        result = subprocess.run(command, capture_output=True, text=True, check=False, timeout=60)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
