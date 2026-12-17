# shellcheck shell=sh
# The argument words by which a sentry takes host directories at the same place in its view, in
# POSIX sh so that busybox runs it too (the census guest, the smoke boot of the host check).
#
#   . sentry-binds.sh
#   sentry_binds BINARY PATH...     # prints "--bind P P " for each path, or "--mount P:P "
#
# The current sentry takes --bind SRC DEST; an older build (a reference sentry, a second arm of the
# performance comparison) takes --mount DIR:PATH. The form follows whether the binary's usage names
# "--bind ". The words are meant for an unquoted expansion: no path may hold a space. The names are
# prefixed because POSIX sh has no local variables.

sentry_binds() {
  sentry_binds_binary=$1
  shift
  if "$sentry_binds_binary" --help 2>&1 | grep -q -- '--bind '; then
    for sentry_binds_path in "$@"; do printf '%s ' --bind "$sentry_binds_path" "$sentry_binds_path"; done
  else
    for sentry_binds_path in "$@"; do printf '%s ' --mount "$sentry_binds_path:$sentry_binds_path"; done
  fi
}
