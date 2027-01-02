# OBS CMake macOS bundle module (non-Xcode generators, #7122)
#
# The Xcode generator turns the XCODE_ATTRIBUTE_* and XCODE_EMBED_* target properties into build settings, Info.plist
# files, embedded frameworks and signing. Ninja ignores them, so on the Linux cross build (preset macos-cross) this
# module reads the properties that cmake/macos/helpers.cmake and the plugins already set and emulates the ones that
# change the shipped bytes. No target and no submodule is edited. The Xcode path never includes this file.
#
# obs_macos_bundle_finalize() runs once, deferred to the end of the top-level directory, when every target exists.

include_guard(GLOBAL)

if(XCODE)
  message(FATAL_ERROR "cmake/macos/bundle.cmake is for non-Xcode generators; Xcode applies the attributes itself.")
endif()

# Every XCODE_ATTRIBUTE_* key used in the tree is listed here as emulated or ignored with the reason. ci/test_macos_app_build.py
# fails when a key found by `git grep` is missing, so a new attribute needs a decision.
set(
  OBS_MACOS_BUNDLE_ATTRIBUTES
  # keys emulated below
  "emulated:CLANG_ENABLE_OBJC_ARC"
  "emulated:CLANG_ENABLE_OBJC_WEAK"
  "emulated:CLANG_ENABLE_MODULES"
  "emulated:CLANG_MODULES_AUTOLINK"
  "emulated:SWIFT_VERSION"
  "emulated:SWIFT_OBJC_BRIDGING_HEADER"
  "emulated:GCC_SYMBOLS_PRIVATE_EXTERN"
  "emulated:GCC_INLINES_ARE_PRIVATE_EXTERN"
  "emulated:DEAD_CODE_STRIPPING"
  "emulated:WARNING_CFLAGS"
  "emulated:GCC_STRICT_ALIASING"
  "emulated:GCC_NO_COMMON_BLOCKS"
  "emulated:GCC_C_LANGUAGE_STANDARD"
  "emulated:CLANG_CXX_LANGUAGE_STANDARD"
  "emulated:GCC_TREAT_WARNINGS_AS_ERRORS"
  "emulated:DEBUG_INFORMATION_FORMAT"
  "emulated:LD_RUNPATH_SEARCH_PATHS"
  "emulated:DYLIB_COMPATIBILITY_VERSION"
  "emulated:DYLIB_CURRENT_VERSION"
  "emulated:MACOSX_DEPLOYMENT_TARGET"
  "emulated:PRODUCT_NAME"
  "emulated:PRODUCT_BUNDLE_IDENTIFIER"
  "emulated:MARKETING_VERSION"
  "emulated:CURRENT_PROJECT_VERSION"
  "emulated:GENERATE_INFOPLIST_FILE"
  "emulated:CODE_SIGN_ENTITLEMENTS"
  "emulated:CODE_SIGN_IDENTITY"
  "emulated:ENABLE_HARDENED_RUNTIME"
  "emulated:OTHER_CODE_SIGN_FLAGS"
  "emulated:INFOPLIST_KEY_"
  # keys with no effect on the bytes of an ad-hoc signed, unpackaged bundle
  "ignored:CLANG_WARN_: diagnostics only; -Wall -Wextra from compiler_common cover the build"
  "ignored:GCC_WARN_: diagnostics only; -Wall -Wextra from compiler_common cover the build"
  "ignored:ENABLE_STRICT_OBJC_MSGSEND: Xcode default for new projects; clang emits the same calls"
  "ignored:ENABLE_TESTABILITY: Debug-only Xcode flag"
  "ignored:ONLY_ACTIVE_ARCH: one architecture per cross build"
  "ignored:SKIP_INSTALL: install steps are Xcode archive concerns; the bundle is built in place"
  "ignored:INSTALL_PATH: install steps are Xcode archive concerns; the bundle is built in place"
  "ignored:COPY_PHASE_STRIP: set to NO in the Xcode build"
  "ignored:ASSETCATALOG_COMPILER_APPICON_NAME: actool needs a Mac; AppIcon.icns is a plain resource instead"
  "ignored:CODE_SIGN_STYLE: ad-hoc signing at link time, no team"
  "ignored:CODE_SIGN_INJECT_BASE_ENTITLEMENTS: entitlements are applied by the sign step from sign-manifest.json"
  "ignored:CODE_SIGNING_ALLOWED: ad-hoc signing at link time"
  "ignored:DEVELOPMENT_TEAM: no team on the cross build"
  "ignored:PROVISIONING_PROFILE_NAME: ci/macos_sign.py embeds the profiles and the camera extension"
  "ignored:PROVISIONING_PROFILE_SPECIFIER: ci/macos_sign.py embeds the profiles and the camera extension"
  "ignored:STRIP_STYLE: stripping is left to the packager"
  "ignored:INFOPLIST_FILE: an empty value only blocks Xcode's own merge"
  "ignored:DEFINES_MODULE: no Clang module map is consumed outside Xcode"
)

# _obs_bundle_all_targets: every real target below a directory
function(_obs_bundle_all_targets dir out)
  set(targets)
  get_property(local_targets DIRECTORY "${dir}" PROPERTY BUILDSYSTEM_TARGETS)
  list(APPEND targets ${local_targets})
  get_property(subdirs DIRECTORY "${dir}" PROPERTY SUBDIRECTORIES)
  foreach(subdir IN LISTS subdirs)
    _obs_bundle_all_targets("${subdir}" sub_targets)
    list(APPEND targets ${sub_targets})
  endforeach()
  set(${out} ${targets} PARENT_SCOPE)
endfunction()

# _obs_bundle_attr: the value of XCODE_ATTRIBUTE_<name> on a target, empty when unset
function(_obs_bundle_attr target name out)
  get_property(value TARGET ${target} PROPERTY XCODE_ATTRIBUTE_${name})
  set(${out} "${value}" PARENT_SCOPE)
endfunction()

# _obs_bundle_flags: compiler and linker flags that Xcode derives from the attributes
function(_obs_bundle_flags target)
  get_target_property(target_type ${target} TYPE)
  if(target_type STREQUAL INTERFACE_LIBRARY OR target_type STREQUAL UTILITY)
    return()
  endif()

  _obs_bundle_attr(${target} CLANG_ENABLE_OBJC_ARC arc)
  if(arc STREQUAL YES)
    # OBS does not enable OBJC/OBJCXX, so .m and .mm sources compile as C and CXX; clang ignores the flag for
    # plain C and C++ (#7181).
    target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-fobjc-arc>")
  endif()
  _obs_bundle_attr(${target} CLANG_ENABLE_MODULES modules)
  if(modules STREQUAL YES)
    target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-fmodules>")
    _obs_bundle_attr(${target} CLANG_MODULES_AUTOLINK autolink)
    if(NOT autolink STREQUAL YES)
      target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-fno-autolink>")
    endif()
  endif()
  _obs_bundle_attr(${target} SWIFT_VERSION swift_version)
  if(swift_version)
    string(REGEX REPLACE "[.]0$" "" swift_version "${swift_version}")
    string(MAKE_C_IDENTIFIER "${target}" module_name)
    set_property(TARGET ${target} PROPERTY Swift_MODULE_NAME "${module_name}")
    target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:Swift>:SHELL:-swift-version ${swift_version}>")
  endif()
  _obs_bundle_attr(${target} SWIFT_OBJC_BRIDGING_HEADER bridging_header)
  if(bridging_header)
    target_compile_options(
      ${target}
      PRIVATE "$<$<COMPILE_LANGUAGE:Swift>:SHELL:-import-objc-header ${bridging_header}>"
    )
  endif()
  _obs_bundle_attr(${target} WARNING_CFLAGS warning_cflags)
  if(warning_cflags)
    separate_arguments(warning_cflags NATIVE_COMMAND "${warning_cflags}")
    target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:${warning_cflags}>")
  endif()
  _obs_bundle_attr(${target} GCC_SYMBOLS_PRIVATE_EXTERN hidden)
  if(hidden STREQUAL YES)
    set_property(TARGET ${target} PROPERTY C_VISIBILITY_PRESET hidden)
    set_property(TARGET ${target} PROPERTY CXX_VISIBILITY_PRESET hidden)
    set_property(TARGET ${target} PROPERTY OBJC_VISIBILITY_PRESET hidden)
    set_property(TARGET ${target} PROPERTY OBJCXX_VISIBILITY_PRESET hidden)
  endif()
  _obs_bundle_attr(${target} GCC_INLINES_ARE_PRIVATE_EXTERN inlines_hidden)
  if(inlines_hidden STREQUAL YES)
    set_property(TARGET ${target} PROPERTY VISIBILITY_INLINES_HIDDEN TRUE)
  endif()
  _obs_bundle_attr(${target} DEAD_CODE_STRIPPING dead_strip)
  if(dead_strip STREQUAL YES AND NOT target_type STREQUAL STATIC_LIBRARY)
    target_link_options(${target} PRIVATE -Wl,-dead_strip)
  endif()
  _obs_bundle_attr(${target} GCC_STRICT_ALIASING strict_aliasing)
  if(strict_aliasing STREQUAL NO)
    target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-fno-strict-aliasing>")
  endif()
  _obs_bundle_attr(${target} GCC_TREAT_WARNINGS_AS_ERRORS werror)
  if(werror STREQUAL YES)
    target_compile_options(${target} PRIVATE "$<$<COMPILE_LANGUAGE:C,CXX,OBJC,OBJCXX>:-Werror>")
  endif()
  _obs_bundle_attr(${target} DYLIB_COMPATIBILITY_VERSION compat)
  if(compat AND target_type STREQUAL SHARED_LIBRARY)
    target_link_options(${target} PRIVATE "LINKER:-compatibility_version,${compat}")
  endif()
  _obs_bundle_attr(${target} DYLIB_CURRENT_VERSION current)
  if(current AND target_type STREQUAL SHARED_LIBRARY)
    target_link_options(${target} PRIVATE "LINKER:-current_version,${current}")
  endif()
endfunction()

# _obs_bundle_rpath: Xcode's LD_RUNPATH_SEARCH_PATHS is what CMAKE_SKIP_RPATH hides from Ninja
function(_obs_bundle_rpath target)
  get_target_property(target_type ${target} TYPE)
  if(NOT target_type MATCHES "^(EXECUTABLE|SHARED_LIBRARY|MODULE_LIBRARY)$")
    return()
  endif()
  get_property(runpath TARGET ${target} PROPERTY XCODE_ATTRIBUTE_LD_RUNPATH_SEARCH_PATHS)
  if(target STREQUAL libobs-opengl OR target STREQUAL frontend-tools)
    target_link_libraries(${target} PRIVATE "$<LINK_LIBRARY:FRAMEWORK,Foundation.framework>")
  endif()
  if(NOT runpath)
    set(runpath "@executable_path/../Frameworks")
  endif()
  set_target_properties(${target} PROPERTIES BUILD_WITH_INSTALL_RPATH TRUE INSTALL_RPATH "${runpath}")
  if(target_type STREQUAL SHARED_LIBRARY)
    # Keep Xcode's unversioned filenames but always give dyld a relocatable install name.
    set_property(TARGET ${target} PROPERTY VERSION)
    set_property(TARGET ${target} PROPERTY SOVERSION)
    set_target_properties(
      ${target}
      PROPERTIES NO_SONAME FALSE MACOSX_RPATH TRUE INSTALL_NAME_DIR "@rpath" BUILD_WITH_INSTALL_NAME_DIR TRUE
    )
  endif()
endfunction()

# _obs_bundle_plist: a complete Info.plist for a bundle target. The target's template (MACOSX_BUNDLE_INFO_PLIST)
# is configured, then every Xcode-generated key is merged in: bundle id, name, versions, every INFOPLIST_KEY_*,
# CFBundleExecutable, CFBundlePackageType and LSMinimumSystemVersion.
function(_obs_bundle_plist target)
  get_target_property(target_type ${target} TYPE)
  get_property(is_bundle TARGET ${target} PROPERTY MACOSX_BUNDLE)
  get_property(is_plugin TARGET ${target} PROPERTY BUNDLE)
  get_property(is_framework TARGET ${target} PROPERTY FRAMEWORK)
  if(NOT is_bundle AND NOT is_plugin AND NOT is_framework)
    return()
  endif()

  _obs_bundle_attr(${target} PRODUCT_NAME product)
  if(NOT product)
    get_property(product TARGET ${target} PROPERTY OUTPUT_NAME)
  endif()
  if(NOT product)
    set(product "${target}")
  endif()
  _obs_bundle_attr(${target} PRODUCT_BUNDLE_IDENTIFIER identifier)
  if(NOT identifier)
    set(identifier "com.obsproject.${target}")
  endif()
  _obs_bundle_attr(${target} MARKETING_VERSION marketing)
  if(NOT marketing)
    set(marketing "${OBS_VERSION_CANONICAL}")
  endif()
  _obs_bundle_attr(${target} CURRENT_PROJECT_VERSION build)
  if(NOT build)
    set(build "${OBS_BUILD_NUMBER}")
  endif()

  get_property(bundle_extension TARGET ${target} PROPERTY BUNDLE_EXTENSION)
  if(bundle_extension STREQUAL systemextension)
    set(package_type SYSX)
  elseif(is_bundle)
    set(package_type APPL)
  elseif(is_framework)
    set(package_type FMWK)
  else()
    set(package_type BNDL)
  endif()

  if(target STREQUAL obs-studio AND NOT OBS_RUST_RELEASE_VERSION)
    set(build "${build}.0")
  endif()
  set(body "")
  string(APPEND body "  <key>CFBundleDevelopmentRegion</key>\n  <string>en</string>\n")
  string(APPEND body "  <key>CFBundleExecutable</key>\n  <string>${product}</string>\n")
  string(APPEND body "  <key>CFBundleIdentifier</key>\n  <string>${identifier}</string>\n")
  string(APPEND body "  <key>CFBundleInfoDictionaryVersion</key>\n  <string>6.0</string>\n")
  string(APPEND body "  <key>CFBundleName</key>\n  <string>${product}</string>\n")
  string(APPEND body "  <key>CFBundlePackageType</key>\n  <string>${package_type}</string>\n")
  string(APPEND body "  <key>CFBundleShortVersionString</key>\n  <string>${marketing}</string>\n")
  string(APPEND body "  <key>CFBundleVersion</key>\n  <string>${build}</string>\n")
  string(APPEND body "  <key>LSMinimumSystemVersion</key>\n  <string>${CMAKE_OSX_DEPLOYMENT_TARGET}</string>\n")

  string(APPEND body "  <key>CFBundleSupportedPlatforms</key><array><string>MacOSX</string></array>\n")

  # INFOPLIST_KEY_* attributes: read from the property list of the target (CMake has no way to enumerate target
  # properties, so the keys the tree uses are probed by name).
  foreach(
    key
    CFBundleDisplayName
    CFBundleIconFile
    NSHumanReadableCopyright
    NSCameraUsageDescription
    NSMicrophoneUsageDescription
    NSAppleEventsUsageDescription
    NSPrincipalClass
    NSSystemExtensionUsageDescription
    LSApplicationCategoryType
    LSUIElement
  )
    get_property(value TARGET ${target} PROPERTY XCODE_ATTRIBUTE_INFOPLIST_KEY_${key})
    if(value)
      if(key STREQUAL LSUIElement)
        string(APPEND body "  <key>${key}</key>\n  <true/>\n")
      else()
        string(APPEND body "  <key>${key}</key>\n  <string>${value}</string>\n")
      endif()
    endif()
  endforeach()

  # The target's own template contributes the keys it already carries (document types, URL schemes, ...)
  get_property(template TARGET ${target} PROPERTY MACOSX_BUNDLE_INFO_PLIST)
  if(NOT template AND NOT is_framework)
    string(APPEND body "  <key>CFBundleLongVersionString</key><string></string>\n")
    string(APPEND body "  <key>CFBundleSignature</key><string>????</string>\n")
    string(APPEND body "  <key>CSResourcesFileMapped</key><true/>\n")
  endif()
  set(template_body "")
  if(template AND EXISTS "${template}")
    file(READ "${template}" template_text)
    string(REGEX MATCH "<dict>(.*)</dict>[ \t\r\n]*</plist>" matched "${template_text}")
    if(matched)
      set(template_body "${CMAKE_MATCH_1}")
      # Preserve explicit display names and development regions in hand-written plug-in templates.
      foreach(key IN ITEMS CFBundleName CFBundleDevelopmentRegion)
        if(template_text MATCHES "<key>${key}</key>[ \t\r\n]*<string>([^<$]+)</string>")
          string(
            REGEX REPLACE
            "<key>${key}</key>[^<]*<string>[^<]*"
            "<key>${key}</key><string>${CMAKE_MATCH_1}"
            body
            "${body}"
          )
        endif()
      endforeach()
      # keys set above win over the template's: drop the template's duplicates
      foreach(
        key
        CFBundleExecutable
        CFBundleIdentifier
        CFBundleName
        CFBundlePackageType
        CFBundleShortVersionString
        CFBundleVersion
        LSMinimumSystemVersion
        CFBundleDevelopmentRegion
        CFBundleInfoDictionaryVersion
      )
        string(
          REGEX REPLACE
          "[ \t]*<key>${key}</key>[ \t\r\n]*<string>[^<]*</string>[ \t]*\n?"
          ""
          template_body
          "${template_body}"
        )
      endforeach()
    endif()
  endif()

  set(plist_dir "${CMAKE_BINARY_DIR}/macos-bundle/${target}")
  set(plist_path "${plist_dir}/Info.plist")
  set(
    plist
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n${body}${template_body}\n</dict>\n</plist>\n"
  )
  # @VAR@ placeholders of the template (e.g. @OBS_..@) are configured here, once
  if(target STREQUAL obs-studio AND NOT OBS_RUST_RELEASE_VERSION)
    get_directory_property(
      OBS_RUST_RELEASE_VERSION
      DIRECTORY "${CMAKE_SOURCE_DIR}/frontend"
      DEFINITION OBS_RUST_VERSION
    )
    string(REPLACE "\${OBS_RUST_RELEASE_VERSION}" "${OBS_RUST_RELEASE_VERSION}" plist "${plist}")
  endif()
  if(package_type STREQUAL SYSX)
    # Only $(TeamIdentifierPrefix) stays: ci/macos_sign.py knows the team, this build does not.
    string(REPLACE "$(PRODUCT_BUNDLE_IDENTIFIER)" "${identifier}" plist "${plist}")
  endif()
  string(CONFIGURE "${plist}" plist @ONLY)
  file(MAKE_DIRECTORY "${plist_dir}")
  file(WRITE "${plist_path}" "${plist}")
  if(is_framework)
    set_property(TARGET ${target} PROPERTY MACOSX_FRAMEWORK_INFO_PLIST "${plist_path}")
  else()
    set_property(TARGET ${target} PROPERTY MACOSX_BUNDLE_INFO_PLIST "${plist_path}")
  endif()
  set_property(TARGET ${target} PROPERTY OUTPUT_NAME "${product}")
endfunction()

# _obs_bundle_embed: XCODE_EMBED_FRAMEWORKS and XCODE_EMBED_PLUGINS of the app copied into the bundle after the build.
# Prebuilt Qt, CEF and Sparkle are copied unmodified so their signatures stay valid; headers are removed
# (XCODE_EMBED_*_REMOVE_HEADERS_ON_COPY) and symlinks are kept (cp -a preserves them).
# The copies hang off ${app}_embed, a target of this (top-level, deferred) directory that runs after the app links:
# add_custom_command(TARGET) only accepts a target created in the calling directory, and the app lives in frontend/
# (#7181).
function(_obs_bundle_embed app)
  set(embed ${app}_embed)
  add_custom_target(${embed} ALL COMMENT "Embed frameworks and plug-ins into ${app}")
  add_dependencies(${embed} ${app})
  file(WRITE "${CMAKE_BINARY_DIR}/macos-bundle/PkgInfo" "APPL????")
  add_custom_command(
    TARGET ${embed}
    POST_BUILD
    COMMAND "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/macos-bundle/PkgInfo" "$<TARGET_BUNDLE_CONTENT_DIR:${app}>"
    VERBATIM
  )
  get_property(frameworks TARGET ${app} PROPERTY XCODE_EMBED_FRAMEWORKS)
  get_property(plugins TARGET ${app} PROPERTY XCODE_EMBED_PLUGINS)
  # Dependencies can also be listed by their OBS:: alias.
  set(canonical "")
  foreach(item IN LISTS frameworks)
    if(TARGET ${item})
      get_property(item TARGET ${item} PROPERTY NAME)
    endif()
    list(APPEND canonical "${item}")
  endforeach()
  set(frameworks "${canonical}")
  list(REMOVE_DUPLICATES frameworks)
  set_property(TARGET ${app} PROPERTY XCODE_EMBED_FRAMEWORKS "${frameworks}")
  list(REMOVE_DUPLICATES plugins)
  set(entries)

  foreach(item IN LISTS frameworks)
    if(TARGET ${item})
      get_target_property(item_type ${item} TYPE)
      get_property(item_framework TARGET ${item} PROPERTY FRAMEWORK)
      get_property(item_bundle TARGET ${item} PROPERTY MACOSX_BUNDLE)
      if(item_framework)
        set(source "$<TARGET_BUNDLE_DIR:${item}>")
        set(name "$<TARGET_BUNDLE_DIR_NAME:${item}>")
        set(kind directory)
      elseif(item_bundle)
        add_custom_command(
          TARGET ${embed}
          POST_BUILD
          COMMAND
            "${CMAKE_COMMAND}" -E copy "${CMAKE_BINARY_DIR}/macos-bundle/PkgInfo" "$<TARGET_BUNDLE_CONTENT_DIR:${item}>"
          VERBATIM
        )
        set(source "$<TARGET_BUNDLE_DIR:${item}>")
        set(name "$<TARGET_BUNDLE_DIR_NAME:${item}>")
        set(kind directory)
      else()
        set(source "$<TARGET_FILE:${item}>")
        set(name "$<TARGET_FILE_NAME:${item}>")
        set(kind file)
      endif()
      add_dependencies(${app} ${item})
    else()
      cmake_path(GET item FILENAME name)
      set(source "${item}")
      if(IS_DIRECTORY "${item}")
        set(kind directory)
      else()
        set(kind file)
      endif()
    endif()
    list(APPEND entries "${kind}|${source}|Frameworks/${name}")
  endforeach()

  foreach(item IN LISTS plugins)
    if(TARGET ${item})
      get_property(item_bundle TARGET ${item} PROPERTY BUNDLE)
      if(item_bundle)
        set(source "$<TARGET_BUNDLE_DIR:${item}>")
        set(name "$<TARGET_BUNDLE_DIR_NAME:${item}>")
        set(kind directory)
      else()
        set(source "$<TARGET_FILE:${item}>")
        set(name "$<TARGET_FILE_NAME:${item}>")
        set(kind file)
      endif()
      add_dependencies(${app} ${item})
      list(APPEND entries "${kind}|${source}|PlugIns/${name}")
    endif()
  endforeach()

  foreach(entry IN LISTS entries)
    string(REPLACE "|" ";" parts "${entry}")
    list(GET parts 0 kind)
    list(GET parts 1 source)
    list(GET parts 2 destination)
    if(kind STREQUAL directory)
      add_custom_command(
        TARGET ${embed}
        POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E make_directory "$<TARGET_BUNDLE_CONTENT_DIR:${app}>/${destination}"
        COMMAND cp -af "${source}/." "$<TARGET_BUNDLE_CONTENT_DIR:${app}>/${destination}"
        COMMAND
          "${CMAKE_COMMAND}" -DROOT=$<TARGET_BUNDLE_CONTENT_DIR:${app}>/${destination} -P
          "${CMAKE_CURRENT_FUNCTION_LIST_DIR}/bundle-strip-headers.cmake"
        COMMENT "Embed ${destination}"
        VERBATIM
      )
    else()
      add_custom_command(
        TARGET ${embed}
        POST_BUILD
        COMMAND "${CMAKE_COMMAND}" -E make_directory "$<TARGET_BUNDLE_CONTENT_DIR:${app}>/Frameworks"
        COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${source}" "$<TARGET_BUNDLE_CONTENT_DIR:${app}>/${destination}"
        COMMENT "Embed ${destination}"
        VERBATIM
      )
    endif()
  endforeach()
endfunction()

# _obs_bundle_sign_manifest: sign-manifest.json beside the app. Every code item, inside-out (children before the
# bundle that holds them), with its entitlements file and options. The packaging step signs from this list.
function(_obs_bundle_sign_manifest app)
  set(entries)
  get_property(frameworks TARGET ${app} PROPERTY XCODE_EMBED_FRAMEWORKS)
  get_property(plugins TARGET ${app} PROPERTY XCODE_EMBED_PLUGINS)
  list(REMOVE_DUPLICATES frameworks)
  list(REMOVE_DUPLICATES plugins)

  # Frameworks, helper apps and dylibs first, then plug-ins, then the app (inside-out).
  foreach(item IN LISTS frameworks)
    if(TARGET ${item})
      get_property(item_framework TARGET ${item} PROPERTY FRAMEWORK)
      get_property(item_bundle TARGET ${item} PROPERTY MACOSX_BUNDLE)
      if(item_framework OR item_bundle)
        set(path "Contents/Frameworks/$<TARGET_BUNDLE_DIR_NAME:${item}>")
      else()
        set(path "Contents/Frameworks/$<TARGET_FILE_NAME:${item}>")
      endif()
      _obs_bundle_attr(${item} CODE_SIGN_ENTITLEMENTS ents)
      set(options "")
    else()
      cmake_path(GET item FILENAME name)
      set(path "Contents/Frameworks/${name}")
      set(ents "")
      # Prebuilt Sparkle and CEF keep the entitlements they were signed with (.github/scripts/.package.zsh)
      if(name MATCHES "Sparkle|CEF|Chromium" OR item MATCHES "Sparkle|cef")
        set(options "preserve-entitlements")
        if(name STREQUAL "Sparkle.framework")
          foreach(child IN ITEMS Autoupdate Updater.app XPCServices/Downloader.xpc XPCServices/Installer.xpc)
            list(APPEND entries "${path}/Versions/B/${child}||${options}")
          endforeach()
        elseif(name STREQUAL "Chromium Embedded Framework.framework")
          file(GLOB libraries RELATIVE "${item}" "${item}/Libraries/*.dylib")
          foreach(child IN LISTS libraries)
            list(APPEND entries "${path}/${child}||${options}")
          endforeach()
        endif()
      else()
        set(options "")
      endif()
    endif()
    list(APPEND entries "${path}|${ents}|${options}")
  endforeach()
  foreach(item IN LISTS plugins)
    if(TARGET ${item})
      get_property(item_bundle TARGET ${item} PROPERTY BUNDLE)
      if(item_bundle)
        set(path "Contents/PlugIns/$<TARGET_BUNDLE_DIR_NAME:${item}>")
      else()
        set(path "Contents/PlugIns/$<TARGET_FILE_NAME:${item}>")
      endif()
      _obs_bundle_attr(${item} CODE_SIGN_ENTITLEMENTS ents)
      list(APPEND entries "${path}|${ents}|")
    endif()
  endforeach()
  get_property(executables GLOBAL PROPERTY _OBS_EXECUTABLES)
  foreach(item IN LISTS executables)
    list(APPEND entries "Contents/MacOS/$<TARGET_FILE_NAME:${item}>||")
  endforeach()
  foreach(item IN ITEMS obs-dal-plugin obs-audio-plugin)
    if(TARGET ${item})
      list(APPEND entries "Contents/Resources/$<TARGET_BUNDLE_DIR_NAME:${item}>||")
    endif()
  endforeach()
  get_property(qt_plugins TARGET ${app} PROPERTY OBS_QT_PLUGINS)
  foreach(item IN LISTS qt_plugins)
    list(APPEND entries "Contents/PlugIns/${item}||")
  endforeach()
  # The signing runner checks out the source tree, not the Linux build directory.
  list(APPEND entries ".|frontend/cmake/macos/entitlements.plist|")
  list(REMOVE_DUPLICATES entries)

  set(
    json
    "{\n  \"schema\": \"obs-macos-sign-manifest/1\",\n  \"identity\": \"${OBS_CODESIGN_IDENTITY}\",\n  \"entries\": [\n"
  )
  set(first TRUE)
  foreach(entry IN LISTS entries)
    string(REPLACE "|" ";" parts "${entry}")
    list(GET parts 0 path)
    list(GET parts 1 ents)
    list(GET parts 2 options)
    if(NOT first)
      string(APPEND json ",\n")
    endif()
    set(first FALSE)
    string(APPEND json "    {\"path\": \"${path}\", \"entitlements\": \"${ents}\", \"options\": \"${options}\"}")
  endforeach()
  string(APPEND json "\n  ]\n}\n")
  file(GENERATE OUTPUT "$<TARGET_BUNDLE_DIR:${app}>/../sign-manifest.json" CONTENT "${json}")
endfunction()

# obs_macos_bundle_finalize: apply the emulations to every target
function(obs_macos_bundle_finalize)
  _obs_bundle_all_targets("${CMAKE_SOURCE_DIR}" targets)
  list(REMOVE_DUPLICATES targets)
  foreach(target IN LISTS targets)
    _obs_bundle_flags(${target})
    _obs_bundle_rpath(${target})
    _obs_bundle_plist(${target})
  endforeach()
  if(TARGET obs-studio)
    _obs_bundle_embed(obs-studio)
    _obs_bundle_sign_manifest(obs-studio)
  endif()
endfunction()

cmake_language(DEFER DIRECTORY "${CMAKE_SOURCE_DIR}" CALL obs_macos_bundle_finalize)
