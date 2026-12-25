# What ./run runs in the container of dgw: the list of the cases, or the ones asked for by their number
set -uo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"

list() {
  echo "./run <number>... | all"
  echo
  local file
  for file in [0-9]*.sh; do printf '  %2d  %s\n' "$((10#${file%%-*}))" "$(sed -n '1s/^# //p' "$file")"; done
}

if [ $# -eq 0 ]; then list; exit 0; fi
if [ "$1" = all ]; then set -- $(ls [0-9]*.sh | sed 's/-.*//'); fi

status=0
for number in "$@"; do
  if ! [[ $number =~ ^[0-9]+$ ]]; then echo "not a number of a case: $number" >&2; list >&2; exit 2; fi
  files=("$(printf '%02d' "$((10#$number))")"-*.sh)
  if [ ! -f "${files[0]}" ]; then echo "there is no case $number" >&2; list >&2; exit 2; fi
  printf '\n━━ %d. %s\n' "$((10#$number))" "$(sed -n '1s/^# //p' "${files[0]}")"
  # its own shell: a case that fails doesn't stop the next one
  bash -c 'set -uo pipefail; . ./lib.sh; . "./$1"' case "${files[0]}" || { status=1; echo "✗ the case $number failed" >&2; }
done
exit $status
