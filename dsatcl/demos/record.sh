#!/usr/bin/env bash
# Record the demo of dsatcl in the book's Docker image (which has dsatcl) and
# copy it into the book, where the appendix plays it.
set -euo pipefail
cd "$(dirname "$0")"
quarto render dsatcl-demo.qmd --to html --output-dir /tmp/dsatcl-demo
cp dsatcl-demo.cast ../../book/2.5e/dsatcl-demo.cast
ls -la ../../book/2.5e/dsatcl-demo.cast
