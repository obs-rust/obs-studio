# Removes headers from an embedded framework or plug-in (XCODE_EMBED_*_REMOVE_HEADERS_ON_COPY), keeping symlinks.
# Usage: cmake -DROOT=<dir> -P bundle-strip-headers.cmake
file(
  GLOB_RECURSE headers
  LIST_DIRECTORIES TRUE
  "${ROOT}/*/Headers"
  "${ROOT}/*/PrivateHeaders"
  "${ROOT}/Headers"
  "${ROOT}/PrivateHeaders"
)
foreach(header IN LISTS headers)
  file(REMOVE_RECURSE "${header}")
endforeach()
