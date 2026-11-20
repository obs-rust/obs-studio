#!/usr/bin/env bash
# ctest reports a crashed test only as "Segmentation fault". Run each failed
# test again under lldb (repeatedly, since crashes can be intermittent) and
# print the faulting stack of every thread, so a macOS-only crash can be
# diagnosed from the log.
show_crash_stacks() {
  local build="$1" failed line name exe attempt out
  failed="$build/Testing/Temporary/LastTestsFailed.log"
  [ -f "$failed" ] || return 0
  command -v lldb >/dev/null || { echo "lldb not found; no crash stacks"; return 0; }
  while IFS= read -r line; do
    name="${line#*:}"
    [ -n "$name" ] || continue
    exe=$(find "$build" -type f -name "$name" -perm -u+x | head -1)
    [ -n "$exe" ] || continue
    echo "== crash stack: $name"
    for attempt in $(seq 1 30); do
      out=$(cd "$(dirname "$exe")" && lldb --batch -o run -k "bt all" -k quit -- "$exe" 2>&1) || true
      if printf '%s' "$out" | grep -q "stop reason = "; then
        printf '%s\n' "$out" | tail -150
        break
      fi
      [ "$attempt" -lt 30 ] || echo "no crash in 30 lldb runs of $name"
    done
  done <"$failed"
}
