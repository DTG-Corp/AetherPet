#!/bin/bash
set -e
DIR="$(cd "$(dirname "$0")" && pwd)"
open "$DIR/crates/pet-ui/src-tauri/target/release/bundle/macos/AetherPet.app"
