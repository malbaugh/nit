#!/bin/sh
# Measure a running nit: memory, mappings, children, disk and CPU. For before/after checks.
# Usage: scripts/resources.sh [pid] [--sample] [--wake]
#   pid defaults to the running `nit daemon`.
#   --sample also runs `sample` for 5 seconds (a profile summary of the process).
#   --wake also samples idle wakeups and power with `top`.
set -u
sample=0
wake=0
pid=""
for arg in "$@"; do
  case "$arg" in
    --sample) sample=1 ;;
    --wake) wake=1 ;;
    *[!0-9]*) echo "not a pid: $arg" >&2; exit 2 ;;
    *) pid="$arg" ;;
  esac
done
if [ -z "$pid" ]; then
  pid=$(pgrep -f 'nit daemon' | head -1)
fi
if [ -z "$pid" ]; then
  echo "no running nit daemon; pass its pid" >&2
  exit 1
fi
echo "== process $pid =="
ps -o pid,ppid,rss,%cpu,etime,command -p "$pid"
echo
echo "== children =="
ps -axo pid,ppid,rss,%cpu,etime,command | awk -v p="$pid" '$2 == p'
echo
echo "== mcp bridges =="
ps -axo pid,rss,etime,command | grep '[n]it mcp' | awk '{ n++; rss += $2 } END { printf "%d processes, %.1f MB RSS\n", n, rss / 1024 }'
echo
echo "== memory =="
vmmap -summary "$pid" 2>/dev/null | grep -E "Physical footprint|Physical footprint \(peak\)|ReadOnly portion|TOTAL" | head -6
heap "$pid" 2>/dev/null | grep -E "All zones|Physical footprint" | head -3
echo
echo "== mappings =="
lsof -p "$pid" 2>/dev/null | awk '$4 ~ /^txt/ { print $9 }' | sed -E \
  's#(/\.git/objects/pack)/.*#\1/pack#; s#(\.local/share/nit)/.*#\1#; s#(/Users/[^/]+/Documents/[^/]+/[^/]+)/.*#\1#; s#(/System/.*)#system#; s#(/usr/.*)#system#' |
  sort | uniq -c | sort -rn | head -12
echo
echo "== disk (~/.local/share/nit) =="
du -sh "$HOME/.local/share/nit"/* 2>/dev/null | sort -h | tail -8
echo
echo "== cpu time =="
ps -o time= -p "$pid"
if [ "$sample" = 1 ] && command -v sample >/dev/null 2>&1; then
  echo
  echo "== sample (5 s) =="
  sample "$pid" 5 1 2>/dev/null | grep -E "Sort by top of stack|Call graph|Total number in stack|Thread_|^ +[0-9]+ " | head -40
fi
if [ "$wake" = 1 ] && command -v top >/dev/null 2>&1; then
  echo
  echo "== idle wakeups and power (two samples) =="
  top -l 2 -pid "$pid" -stats pid,cpu,idlew,power | grep -E "PID|^ *$pid " | tail -3
fi
