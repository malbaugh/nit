#!/bin/sh
# Benchmarks nit's repository Finder on a checkout: indexing, 30 greps and a file search, with
# elapsed time, RSS and mapped-file counts. Usage: scripts/bench-finder.sh <checkout>
set -eu
if [ $# -lt 1 ]; then
  echo "usage: scripts/bench-finder.sh <checkout>" >&2
  exit 2
fi
root=$(cd "$1" && pwd)
cd "$(dirname "$0")/.."
cargo build --profile local --manifest-path crates/Cargo.toml -p nit-core --example finder_bench >/dev/null
bin=crates/target/local/examples/finder_bench
case "$(uname -s)" in
  Darwin)
    /usr/bin/time -l "$bin" "$root" 2>&1 | grep -E "index ready|settled|greps|file search|maximum resident"
    ;;
  *)
    /usr/bin/time -v "$bin" "$root" 2>&1 | grep -E "index ready|settled|greps|file search|Maximum resident"
    ;;
esac
