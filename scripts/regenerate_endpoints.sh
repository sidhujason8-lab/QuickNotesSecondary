#!/bin/bash
set -e
cd "$(dirname "$0")/.."
endpoint-gen --config-dir config/
mkdir -p src/codegen
cp generated/model.rs src/codegen/model.rs
cargo fmt -- src/codegen/model.rs
echo "Regenerated src/codegen/model.rs"
