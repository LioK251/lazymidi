#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked --release -p lazymidi-transkun --bin lazymidi-transcriber
# Only the transcription helper loads Microsoft's separately signed ONNX Runtime.
codesign --force --options runtime --sign "${APPLE_SIGNING_IDENTITY:--}" \
  --entitlements src-tauri/transcriber.entitlements.plist target/release/lazymidi-transcriber
