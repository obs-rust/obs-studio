#!/usr/bin/env zsh

builtin emulate -L zsh
setopt EXTENDED_GLOB
setopt PUSHD_SILENT
setopt ERR_EXIT
setopt ERR_RETURN
setopt NO_UNSET
setopt PIPE_FAIL
setopt NO_AUTO_PUSHD
setopt NO_PUSHD_IGNORE_DUPS
setopt FUNCTION_ARGZERO

## Enable for script debugging
#setopt WARN_CREATE_GLOBAL
#setopt WARN_NESTED_VAR
#setopt XTRACE

if (( ! ${+CI} )) {
  print -u2 -PR "%F{1}    ✖︎ ${ZSH_ARGZERO:t:r} requires CI environment.%f"
  exit 1
}

autoload -Uz is-at-least && if ! is-at-least 5.9; then
  print -u2 -PR "%F{1}${funcstack[1]##*/}:%f Running on Zsh version %B${ZSH_VERSION}%b, but Zsh %B5.9%b is the minimum supported version. Upgrade Zsh to fix this issue."
  exit 1
fi

TRAPZERR() {
  print -u2 -PR "::error::%F{1}    ✖︎ script execution error.%f"
  print -PR -e "
  Callstack:
  ${(j:\n     :)funcfiletrace}
  "

  exit 2
}

build() {
  if (( ! ${+SCRIPT_HOME} )) typeset -g SCRIPT_HOME=${ZSH_ARGZERO:A:h}
  local host_os=${${(s:-:)ZSH_ARGZERO:t:r}[2]}
  local project_root=${SCRIPT_HOME:A:h:h}

  fpath=(${SCRIPT_HOME}/utils.zsh ${fpath})
  autoload -Uz log_group log_error log_output check_${host_os}

  local -i debug=0

  local target
  local -r -a _valid_targets=(
    macos-x86_64
    macos-arm64
    ubuntu-x86_64
  )

  local config='RelWithDebInfo'
  local -r -a _valid_configs=(Debug RelWithDebInfo Release MinSizeRel)
  local -i codesign=0
  local -i analyze=0

  local -a args
  while (( # )) {
    case ${1} {
      -t|--target|-c|--config)
        if (( # == 1 )) || [[ ${2:0:1} == '-' ]] {
          log_error "Missing value for option %B${1}%b"
          exit 2
        }
        ;;
    }
    case ${1} {
      --) shift; args+=($@); break ;;
      -a|--analyze) analyze=1; shift ;;
      -t|--target)
        if (( ! ${_valid_targets[(Ie)${2}]} )) {
          log_error "Invalid value %B${2}%b for option %B${1}%b"
          exit 2
        }
        target=${2}
        shift 2
        ;;
      -c|--config)
        if (( ! ${_valid_configs[(Ie)${2}]} )) {
          log_error "Invalid value %B${2}%b for option %B${1}%b"
          exit 2
        }
        config=${2}
        shift 2
        ;;
      -s|--codesign) codesign=1; shift ;;
      --debug) debug=1; shift ;;
      *) log_error "Unknown option: %B${1}%b"; log_output ${_usage}; exit 2 ;;
    }
  }

  : "${target:="${host_os}-${CPUTYPE}"}"

  set -- ${(@)args}

  check_${host_os}

  if [[ ${host_os} == ubuntu ]] {
    autoload -Uz setup_ubuntu setup_zccache
    setup_zccache
    setup_ubuntu
  }

  local product_name='obs-studio'

  pushd ${project_root}

  local -a cmake_args=()
  local -a cmake_build_args=(--build)
  local -a cmake_install_args=(--install)

  if (( debug )) cmake_args+=(--debug-output)

  if [[ -n "${ENABLE_RUST_LIBOBS:-}" ]] {
    case ${ENABLE_RUST_LIBOBS} {
      ON|OFF) cmake_args+=(-DENABLE_RUST_LIBOBS:BOOL=${ENABLE_RUST_LIBOBS}) ;;
      *) log_error "ENABLE_RUST_LIBOBS must be ON or OFF"; return 2 ;;
    }
  }

  case ${target} {
    macos-*)
      cmake_args+=(
        --preset 'macos-ci'
        -DCMAKE_OSX_ARCHITECTURES:STRING=${target##*-}
        -DENABLE_VST3:BOOL=ON
      )

      if (( debug )) {
        cmake_args+=(CMAKE_XCODE_ATTRIBUTE_COMPILATION_CACHE_ENABLE_DIAGNOSTIC_REMARKS:STRING=YES)
      }

      typeset -gx NSUnbufferedIO=YES

      typeset -gx CODESIGN_IDENT="${CODESIGN_IDENT:--}"
      if (( codesign )) && [[ -z ${CODESIGN_TEAM} ]] {
        typeset -gx CODESIGN_TEAM="$(print "${CODESIGN_IDENT}" | /usr/bin/sed -En 's/.+\((.+)\)/\1/p')"
      }

      log_group "Configuring ${product_name}..."
      cmake -S ${project_root} ${cmake_args}

      log_group "Building ${product_name}..."
      run_xcodebuild() {
        if (( debug )) {
          xcodebuild ${@}
        } else {
          local renderer=github-actions
          if [[ ${GITHUB_EVENT_NAME} == push ]] renderer=terminal

          # xcbeautify drops the xcodebuild lines that explain a script-phase
          # or signing failure, leaving only "script execution error" (#7096).
          # Keep the raw output and show it when the build fails.
          local raw_log="${RUNNER_TEMP:-${TMPDIR:-/tmp}}/xcodebuild-${$}-${RANDOM}.log"
          local -i xc_status=0
          xcodebuild ${@} 2>&1 | tee ${raw_log} | xcbeautify --renderer ${renderer} || xc_status=$?
          if (( xc_status )) {
            log_group "xcodebuild failed (exit ${xc_status}): raw errors and last 200 lines of ${raw_log}"
            grep -nE '(error|fatal|failed|FAILED|returned [1-9])' ${raw_log} | tail -n 100 || :
            print -- '----------------------------------------------------------------'
            tail -n 200 ${raw_log} || :
            log_group
            return ${xc_status}
          }
        }
      }

      local -a build_args=(
        ONLY_ACTIVE_ARCH=NO
        -project obs-studio.xcodeproj
        -target obs-studio
        -destination "generic/platform=macOS,name=Any Mac"
        -configuration ${config}
        -parallelizeTargets
        -hideShellScriptEnvironment
        build
      )
      # The application target pulls in production hybrid libobs directly.

      local -a archive_args=(
        ONLY_ACTIVE_ARCH=NO
        -project obs-studio.xcodeproj
        -scheme obs-studio
        -destination "generic/platform=macOS,name=Any Mac"
        -archivePath obs-studio.xcarchive
        -parallelizeTargets
        -hideShellScriptEnvironment
        archive
      )

      local -a export_args=(
        -exportArchive
        -archivePath obs-studio.xcarchive
        -exportOptionsPlist exportOptions.plist
        -exportPath ${project_root}/build_macos
      )

      local -a analyze_args=(
        CLANG_ANALYZER_OUTPUT=sarif
        CLANG_ANALYZER_OUTPUT_DIR=${project_root}/analytics
        -project obs-studio.xcodeproj
        -target obs-studio
        -destination "generic/platform=macOS,name=Any Mac"
        -configuration ${config}
        -parallelizeTargets
        -hideShellScriptEnvironment
        analyze
      )

      pushd build_macos
      if (( analyze )) {
        run_xcodebuild ${analyze_args}
      } else {
        if [[ ${GITHUB_EVENT_NAME} == push && ${GITHUB_REF_NAME} =~ [0-9]+.[0-9]+.[0-9]+(-(rc|beta).+)? ]] {
          run_xcodebuild ${archive_args}
          run_xcodebuild ${export_args}
        } else {
          run_xcodebuild ${build_args}

          local bundle_name=OBS
          if grep -q '^ENABLE_RUST_LIBOBS:BOOL=ON$' CMakeCache.txt; then
            bundle_name=OBS-Studio-Rust
          fi
          rm -rf "${bundle_name}.app"
          mkdir "${bundle_name}.app"
          ditto "frontend/${config}/${bundle_name}.app" "${bundle_name}.app"
        }
      }
      popd
      ;;
    ubuntu-*)
      local cmake_bin='/usr/bin/cmake'
      cmake_args+=(
        --preset ubuntu-ci
        -DENABLE_BROWSER:BOOL=ON
        -DENABLE_VST3:BOOL=ON
        -DCEF_ROOT_DIR:PATH="${project_root}/.deps/cef_binary_${CEF_VERSION}_${target//ubuntu-/linux_}"
      )
      # The Rust build of libobs (obs-rust/obs-studio#140): CI sets
      # ENABLE_RUST_LIBOBS=ON for the Rust variant of the Ubuntu job.
      if [[ ${ENABLE_RUST_LIBOBS:-OFF} == ON ]] cmake_args+=(-DCMAKE_INSTALL_PREFIX:PATH=/usr)

      cmake_build_args+=(build_${target%%-*} --config ${config} --parallel)
      cmake_install_args+=(build_${target%%-*} --prefix ${project_root}/build_${target%%-*}/install/${config})

      export CLICOLOR_FORCE=1

      log_group "Configuring ${product_name}..."
      ${cmake_bin} -S ${project_root} ${cmake_args}

      log_group "Building ${product_name}..."
      if (( debug )) cmake_build_args+=(--verbose)
      local build_log
      build_log=$(mktemp "${RUNNER_TEMP:-${TMPDIR:-/tmp}}/obs-build-ubuntu.XXXXXX")
      if ! ${cmake_bin} ${cmake_build_args} 2>&1 | tee "${build_log}"; then
        if grep -qE 'zccache\[err\]\[R\]: (daemon response failure|broken connection to daemon)' "${build_log}"; then
          print -u2 -PR "::warning::zccache daemon dropped a compile; retrying once without the cache (#7588)"
          zccache stop || true
          local marker
          for marker in \
            "${ZCCACHE_CACHE_DIR:-/nonexistent}"/v*/daemon-*.lock.spawn-failed(N) \
            "${ZCCACHE_CACHE_DIR:-/nonexistent}"/v*/daemon.running-process.json(N); do
            rm -f -- "${marker}"
          done
          rm -f -- "${build_log}"
          ZCCACHE_DISABLE=1 ${cmake_bin} ${cmake_build_args}
        else
          rm -f -- "${build_log}"
          return 1
        fi
      else
        rm -f -- "${build_log}"
      fi

      log_group "Installing ${product_name}..."
      if (( debug )) cmake_install_args+=(--verbose)
      ${cmake_bin} ${cmake_install_args}
      ;;
  }
  popd
  log_group
}

build ${@}
