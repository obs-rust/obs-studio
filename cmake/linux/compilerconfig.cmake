# OBS CMake Linux compiler configuration module

include_guard(GLOBAL)

include(ccache)
include(zccache)
include(compiler_common)

# Test builds compute floats strictly (#3422): no multiply-add contraction into
# an FMA. The hosted runners' gcc contracts by default and the Tier 2 image's
# gcc does not, while Rust never does, so exact C-vs-Rust and golden float
# comparisons would depend on the host. The C oracle and the sanitizer passes
# pass the same flag; app and release builds keep the compiler default.
# test_float_contraction fails when this is missing on a host that contracts.
if(ENABLE_UNIT_TESTS)
  add_compile_options("$<$<COMPILE_LANGUAGE:C,CXX>:-ffp-contract=off>")
endif()

option(ENABLE_COMPILER_TRACE "Enable Clang time-trace (requires Clang and Ninja)" OFF)
mark_as_advanced(ENABLE_COMPILER_TRACE)

# Position-independent code and executables everywhere. A Qt built with
# reduce-relocations (-Bsymbolic-functions; the glibc 2.28 AppImage's Qt, #926)
# requires application code compiled with -fPIC, "and not with -fPIE"
# (qcompilerdetection.h): otherwise a Qt function the executable references
# gets a second, canonical address in it, the pointer-to-member comparisons
# behind signals and slots fail, and OBS crashes in QObject::connect or while
# emitting. So: -fPIC for every target (CMake would pick -fPIE for
# executables), linked as PIE. Ubuntu's GCC defaults to PIE and Debian's Qt has
# no reduce-relocations, which is why the Ubuntu build never showed this.
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
include(CheckPIESupported)
check_pie_supported(LANGUAGES C CXX)
set(CMAKE_C_COMPILE_OPTIONS_PIE ${CMAKE_C_COMPILE_OPTIONS_PIC})
set(CMAKE_CXX_COMPILE_OPTIONS_PIE ${CMAKE_CXX_COMPILE_OPTIONS_PIC})
# With LTO the code is generated at link time from the link line's flags, so
# the link options must say -fPIC too, or the executable still gets copy
# relocations of Qt's data (QCoreApplication::staticMetaObject, ...): Qt and
# OBS then use different copies, and qGuiApp reads as null during startup.
set(CMAKE_C_LINK_OPTIONS_PIE -fPIC -pie)
set(CMAKE_CXX_LINK_OPTIONS_PIE -fPIC -pie)

# gcc options for C
set(
  _obs_gcc_c_options
  $<$<BOOL:${OBS_COMPILE_DEPRECATION_AS_WARNING}>:-Wno-error=deprecated-declarations>
  -fno-strict-aliasing
  -fopenmp-simd
  -Wdeprecated-declarations
  -Wempty-body
  -Wenum-conversion
  -Werror=return-type
  -Wextra
  -Wformat
  -Wformat-security
  -Wno-conversion
  -Wno-float-conversion
  -Wno-implicit-fallthrough
  -Wno-missing-braces
  -Wno-missing-field-initializers
  -Wno-sign-conversion
  -Wno-trigraphs
  -Wno-unknown-pragmas
  -Wno-unused-function
  -Wno-unused-label
  -Wparentheses
  -Wswitch
  -Wuninitialized
  -Wunreachable-code
  -Wunused-parameter
  -Wunused-value
  -Wunused-variable
  -Wvla
)

# The Qt lane reads these warnings to find names MSVC rejects (C4456-C4459,
# ci/linux_qt_frontend_shadow.py, #7804). GCC reports more than MSVC, so they
# stay warnings.
option(OBS_SHADOW_WARNINGS "Print GCC's -Wshadow warnings for C++" OFF)
mark_as_advanced(OBS_SHADOW_WARNINGS)
if(OBS_SHADOW_WARNINGS)
  set(_obs_gcc_cxx_shadow -Wshadow -Wno-error=shadow)
else()
  set(_obs_gcc_cxx_shadow -Wno-shadow)
endif()

add_compile_options(
  -fopenmp-simd
  "$<$<COMPILE_LANG_AND_ID:C,GNU>:${_obs_gcc_c_options}>"
  "$<$<COMPILE_LANG_AND_ID:C,GNU>:-Wint-conversion;-Wundef;-Wdouble-promotion;-Wcast-qual;-Wformat=2;-Wpedantic;-Wshadow;-Wmissing-prototypes;-Wstrict-prototypes;-Wpointer-sign>"
  "$<$<COMPILE_LANG_AND_ID:CXX,GNU>:${_obs_gcc_c_options}>"
  "$<$<COMPILE_LANG_AND_ID:CXX,GNU>:${_obs_gcc_cxx_shadow};-Winvalid-offsetof;-Wno-overloaded-virtual>"
  "$<$<COMPILE_LANG_AND_ID:C,Clang>:${_obs_clang_c_options}>"
  "$<$<COMPILE_LANG_AND_ID:CXX,Clang>:${_obs_clang_cxx_options}>"
  # The Linux C uses two GNU extensions on purpose: `, ##__VA_ARGS__` in the
  # blog() wrappers and statement expressions from glibc/libobs macros. GCC's
  # -Wpedantic accepts them under gnu17; Clang's flags them, which stopped a
  # Clang build of libobs (#3398).
  "$<$<COMPILE_LANG_AND_ID:C,Clang>:-Wno-gnu-zero-variadic-macro-arguments;-Wno-gnu-statement-expression-from-macro-expansion>"
)

# CMake switch for warnings as errors to CMake < 3.24
if(CMAKE_VERSION VERSION_LESS 3.24.0)
  if(CMAKE_COMPILE_WARNING_AS_ERROR)
    add_compile_options(-Werror)
  endif()
endif()

if(CMAKE_CXX_COMPILER_ID STREQUAL GNU)
  # * Disable false-positive warning in GCC 12.1.0 and later
  # * https://gcc.gnu.org/bugzilla/show_bug.cgi?id=105562
  if(CMAKE_C_COMPILER_VERSION VERSION_GREATER_EQUAL 12.1.0)
    add_compile_options(-Wno-error=maybe-uninitialized)
  endif()

  # * Add warning for infinite recursion (added in GCC 12)
  # * Also disable warnings for stringop-overflow due to https://gcc.gnu.org/bugzilla/show_bug.cgi?id=106297
  if(CMAKE_C_COMPILER_VERSION VERSION_GREATER_EQUAL 12.0.0)
    add_compile_options(-Winfinite-recursion -Wno-stringop-overflow)
  endif()

  if(CMAKE_SYSTEM_PROCESSOR STREQUAL aarch64)
    add_compile_options(-Wno-error=type-limits)
  endif()
endif()

# Enable compiler and build tracing (requires Ninja generator)
if(ENABLE_COMPILER_TRACE AND CMAKE_GENERATOR STREQUAL "Ninja")
  add_compile_options($<$<COMPILE_LANG_AND_ID:C,Clang>:-ftime-trace> $<$<COMPILE_LANG_AND_ID:CXX,Clang>:-ftime-trace>)
else()
  set(ENABLE_COMPILER_TRACE OFF CACHE STRING "Enable Clang time-trace (required Clang and Ninja)" FORCE)
endif()

add_compile_definitions($<$<CONFIG:DEBUG>:DEBUG> $<$<CONFIG:DEBUG>:_DEBUG> SIMDE_ENABLE_OPENMP)
