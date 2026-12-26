#!/usr/bin/env bash
# Quick check for mistakes without building the program
cd "$(dirname "$0")"; source ./env.sh; cargo +stable-x86_64-pc-windows-msvc check --message-format short 2>&1 | grep -E "error|Finished" | cut -c1-${1:-420}
