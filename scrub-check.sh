#!/usr/bin/env bash
# scrub-check.sh — fail if any private/operational token appears in a tree
# meant for a PUBLIC TrickyBMC repo. Run before seeding/pushing anything public.
# Usage: scrub-check.sh [DIR]   (default: current dir)
#
# This file ships only GENERIC structural patterns, so it is itself safe to
# publish. Unit-specific literals (a board's serials, SMBIOS UUID, BMC MAC,
# default passwords) must NEVER be committed. Keep them in a local, gitignored
# file and the scan picks them up automatically:
#     .scrub-local   — one extended-regex (ERE) per line; blank/'#' lines ignored
# Share that file out of band, never through git.
set -u
DIR="${1:-.}"

# Generic things that must never reach a public repo. Model-level identifiers
# (board product names, BIOS version, onboard-device list) are fine and NOT here.
PATTERNS=(
  '172\.(16|24)\.[0-9]{1,3}\.[0-9]{1,3}'       # RFC1918 lab IPs
  'admin[:/]admin'                             # default web/IPMI creds
  '[A-Za-z0-9._%+-]+@(gmail|googlemail)\.com'  # maintainer personal email
  '\bsysadmin\b'                               # AMI uid-0 account name
  '([0-9a-fA-F]{2}:){5}[0-9a-fA-F]{2}'         # any MAC address
)

# Optional local, gitignored unit-specific literals (never committed).
if [ -f "$DIR/.scrub-local" ]; then
  while IFS= read -r line; do
    case "$line" in ''|'#'*) continue ;; esac
    PATTERNS+=("$line")
  done < "$DIR/.scrub-local"
fi

hits=0
for p in "${PATTERNS[@]}"; do
  if grep -rniE --binary-files=without-match "$p" "$DIR" \
       --exclude-dir=.git --exclude="$(basename "$0")" --exclude=.scrub-local 2>/dev/null; then
    hits=1
  fi
done

if [ "$hits" -ne 0 ]; then
  echo "SCRUB FAIL — private tokens found above; do NOT publish." >&2
  exit 1
fi
echo "scrub OK — no private tokens in $DIR"
