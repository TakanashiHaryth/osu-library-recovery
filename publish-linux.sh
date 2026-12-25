#!/usr/bin/env bash
set -e

echo "========================================================"
echo "Building Osu_Library_Recovery for Linux (Rust + egui)"
echo "========================================================"

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

cargo build --release --bin Osu_Library_Recovery
mkdir -p "./publish/Osu_Library_Recovery_Linux"
cp "./target/release/Osu_Library_Recovery" "./publish/Osu_Library_Recovery_Linux/Osu_Library_Recovery"
chmod +x "./publish/Osu_Library_Recovery_Linux/Osu_Library_Recovery"

echo ""
echo "========================================================"
echo "Build complete! Executable is located at:"
echo "  publish/Osu_Library_Recovery_Linux/Osu_Library_Recovery"
echo "========================================================"
