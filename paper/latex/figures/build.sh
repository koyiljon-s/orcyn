#!/usr/bin/env bash
# Rebuild every figure PDF from its .tex source (needs tectonic: brew install tectonic).
set -euo pipefail
cd "$(dirname "$0")"
for f in fig-*.tex; do
  echo "building ${f%.tex}.pdf"
  tectonic -c minimal "$f"
done
