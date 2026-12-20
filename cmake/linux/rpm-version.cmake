# RPM package version for OBS-Studio-Rust releases. RPM forbids "-" inside
# Version (the "-" separates Version from Release), and CPackRPM's default
# fallback replaces "-" with "_", which sorts 0.1.0_beta.X *after* 0.1.0.
# Replacing "-" with "~" makes 0.1.0~beta.X sort below 0.1.0, and epoch 1 puts
# OBS-Studio-Rust release versions above older git-describe versions
# (33.0.0~beta6...).
include_guard(GLOBAL)

function(obs_rpm_version version epoch)
  string(REGEX REPLACE "-" "~" rpm "${OBS_RUST_RELEASE_VERSION}")
  set(${version} "${rpm}" PARENT_SCOPE)
  set(${epoch} "1" PARENT_SCOPE)
endfunction()
