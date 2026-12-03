#!/usr/bin/env bash
# Print the notes for one version from CHANGELOG.md: the lines under `## [<version>]`, up to the
# next version heading or the link list at the bottom. Fails when the section is missing or empty,
# so a tag can't be released without notes.
#
# Usage: packaging/release-notes.sh <version> [changelog]
set -euo pipefail

version="${1:?usage: packaging/release-notes.sh <version> [changelog]}"
changelog="${2:-$(dirname "${BASH_SOURCE[0]}")/../CHANGELOG.md}"

notes="$(awk -v head="## [$version]" '
  index($0, head) == 1 { found = 1; next }
  found && (/^## \[/ || /^\[[^]]+\]: /) { exit }
  found { print }
' "$changelog")"

# Trim blank lines at either end.
notes="$(printf '%s\n' "$notes" | sed -e '/./,$!d' | sed -e ':a' -e '/^\n*$/{$d;N;ba' -e '}')"
if [[ -z "$notes" ]]; then
  echo "error: $changelog has no notes under '## [$version]'. Add that section (the next release's) to the top of CHANGELOG.md." >&2
  exit 1
fi
printf '%s\n' "$notes"
