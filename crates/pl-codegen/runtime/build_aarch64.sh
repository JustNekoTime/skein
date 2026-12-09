#!/bin/sh
# Compatibility alias: from now on one script rebuilds both architectures.
#
# Kept so that muscle memory and older notes keep working; see build.sh.
set -eu
exec "$(dirname "$0")/build.sh" "$@"
