# What the cases use: q runs a query and shows it; parallel runs many at the same time
LINES_MAX=${LINES_MAX:-40}

now() { local t=${EPOCHREALTIME/[.,]/}; echo $((t / 1000)); }

# q [options of dgw] <query> [data]: the query, the first lines of what it answers, and the time dgw took
q() {
  local options=()
  while [[ $1 == -* ]]; do options+=("$1" "$2"); shift 2; done
  local query=$1 data=${2:-'{}'} started out code lines
  printf '\n%s\n' "$query"
  if [ "$data" != '{}' ]; then echo "data: $data"; fi
  echo
  started=$(now)
  out=$(dgw execute "$query" -d "$data" "${options[@]}" 2>&1); code=$?
  local ms=$(($(now) - started))
  head -n "$LINES_MAX" <<< "$out"
  lines=$(wc -l <<< "$out")
  if [ "$lines" -gt "$LINES_MAX" ]; then echo "… ($((lines - LINES_MAX)) more lines: LINES_MAX=$lines ./run …)"; fi
  echo "── $ms ms, exit code $code"
  return $code
}

# as <user> <what q takes>: q with the credential of another user of the gateway (its API key is its name)
as() {
  printf '\n── as %s\n' "$1"
  DATA_GATEWAY_API_KEY=$1 q "${@:2}"
}

# refused <what q or as take>: it has to fail with a 403
refused() {
  local out
  if out=$("$@"); then echo "$out"; echo "✗ it should have been refused" >&2; return 1; fi
  echo "$out"
  grep -q ', 403)' <<< "$out" && echo "── refused, as expected"
}

# parallel <calls> <at the same time> <function>: calls the function with 1, 2… (it prints a query and, in another
# line, its data), runs each query with a dgw of its own, and sums up the times. Fails when a call does.
parallel() {
  local calls=$1 at_once=$2 folder started elapsed
  folder=$(mktemp -d)
  export -f "$3" now
  export FOLDER=$folder NEXT=$3
  echo "$calls calls, $at_once at the same time"
  started=$(now)
  seq "$calls" | xargs -P "$at_once" -I{} bash -c '
    { read -r query; read -r data; } < <("$NEXT" {})
    started=$(now)
    error=$(dgw execute "$query" -d "$data" --compact 2>&1 > /dev/null) && ok=1 || ok=0
    echo "$(($(now) - started)) $ok" > "$FOLDER/{}.time"
    if [ $ok = 0 ]; then echo "$error" | head -1 > "$FOLDER/{}.error"; fi'
  elapsed=$(($(now) - started))
  cat "$folder"/*.time | sort -n | awk -v elapsed="$elapsed" '
    { ms[NR] = $1; ok += $2 }
    function at(p) { i = int(NR * p + 0.999999); return ms[i < 1 ? 1 : i] }
    END {
      printf "answered: %d   failed: %d   time: %.1f s   queries/s: %.0f\n", ok, NR - ok, elapsed / 1000, NR * 1000 / elapsed
      printf "each call (ms, with the start of dgw): p50 %d   p95 %d   p99 %d   max %d\n", at(.5), at(.95), at(.99), ms[NR]
    }'
  local failed=0
  if ls "$folder"/*.error > /dev/null 2>&1; then
    failed=1
    echo "the errors:"; cat "$folder"/*.error | cut -c1-200 | sort | uniq -c | sort -rn | head -5
  fi
  rm -r "$folder"
  return $failed
}

# many <stream | execute> <query> [options of dgw]: reads every row of the query, only to count them: the rows, their size,
# the time until the first one and until the last one. With stream they come as the gateway reads them; with execute, in
# one answer. Fails when dgw does or when nothing comes.
many() {
  local how=$1 query=$2 file started first elapsed rows bytes status
  shift 2
  printf '\n%s, %s\n' "$how" "$query"
  file=$(mktemp)
  started=$(now)
  dgw "$how" "$query" -o ndjson --timeout 30m "$@" | {
    IFS= read -r row && echo "$(now) ${#row}" && wc -lc
  } > "$file"
  status=${PIPESTATUS[0]}
  elapsed=$(($(now) - started))
  { read -r first bytes; read -r rows size; } < "$file"
  rm "$file"
  if [ "$status" != 0 ] || [ -z "${rows:-}" ]; then echo "── it failed: exit code $status"; return 1; fi
  awk -v rows=$((rows + 1)) -v bytes=$((size + bytes + 1)) -v first=$((first - started)) -v ms="$elapsed" 'BEGIN {
    printf "── %d rows, %.1f MB in %.1f s (the first one in %.2f s): %d rows/s, %.0f MB/s\n",
      rows, bytes / 1e6, ms / 1000, first / 1000, rows * 1000 / ms, bytes / 1000 / ms }'
}
