#!/bin/sh
# Build the Python extension and put it in python/soarlite (import it with PYTHONPATH=python).
set -e
cd "$(dirname "$0")/.."
cargo build --release -p soar-py
cp target/release/lib_soarlite.so python/soarlite/_soarlite.abi3.so
