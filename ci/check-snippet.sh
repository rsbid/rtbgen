#!/usr/bin/env bash
# The canonical snippets must be character-for-character identical in every
# artifact that teaches the API. A divergence makes a model synthesise a third
# form instead of reusing the one it was given.
#
# Two snippets are pinned: the request quickstart (its `use` line imports
# `Currency`) and the request/response pair (its `use` line imports
# `ResponseProfile`). A snippet is identified by a substring of its `use` line,
# so adding another example to a file cannot shift which block is compared.
set -euo pipefail

cd "$(dirname "$0")/.."

extract() {
  awk -v sig="$2" '
    /^[[:space:]]*(\/\/! )?use rtbgen::\{/ { capture = (index($0, sig) > 0) }
    capture {
      line = $0
      sub(/^[[:space:]]*\/\/! ?/, "", line)
      sub(/^[[:space:]]*/, "", line)
      if (line == "" || line ~ /^fn main/ || line ~ /^#\[/ || line ~ /^clippy::/ || line ~ /^reason =/ || line ~ /^\)\]/) next
      print line
    }
    capture && /to_json_string\(\);/ { exit }
  ' "$1"
}

check() {
  local signature="$1"
  shift

  local reference
  reference=$(extract "$1" "$signature")
  if [[ -z "$reference" ]]; then
    echo "no snippet whose \`use\` line contains \`$signature\` in $1"
    exit 1
  fi

  local file other
  for file in "$@"; do
    other=$(extract "$file" "$signature")
    if [[ "$other" != "$reference" ]]; then
      echo "snippet \`$signature\` differs in $file:"
      diff <(printf '%s\n' "$reference") <(printf '%s\n' "$other") || true
      exit 1
    fi
  done

  echo "snippet \`$signature\` is identical in every artifact"
}

check 'Currency,' \
  README.md \
  llms.txt \
  skills/rtbgen/SKILL.md \
  crates/rtbgen/examples/01_quickstart.rs \
  crates/rtbgen/src/lib.rs

check 'ResponseProfile' \
  README.md \
  llms.txt \
  skills/rtbgen/SKILL.md \
  crates/rtbgen/src/lib.rs
