#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

identity="${AINOTATE_SIGN_ID:-$(security find-identity -v -p codesigning | awk '/Apple Development/ && !found {print $2; found = 1}')}"
if [[ -z "$identity" || "$identity" == "-" ]]; then
    echo "A signing identity is required. Set AINOTATE_SIGN_ID or add an Apple Development identity to the keychain." >&2
    exit 1
fi

cargo build --release --locked --target-dir target
build_stage=$(mktemp -d target/.ainotate.XXXXXX)
install_stage=""
cleanup() {
    rm -rf "$build_stage"
    if [[ -n "$install_stage" ]]; then rm -rf "$install_stage"; fi
}
trap cleanup EXIT

app="$build_stage/ainotate.app"
mkdir -p "$app/Contents/MacOS"
cp target/release/ainotate "$app/Contents/MacOS/ainotate"
cp bundle/Info.plist "$app/Contents/Info.plist"
codesign --force --sign "$identity" "$app"
codesign --verify --strict "$app"

# Both bundles are staged on their destination volume before the old copy moves.
publish() {
    local source="$1" destination="$2" operation="create"
    if [[ -e "$destination" || -L "$destination" ]]; then
        if [[ -L "$destination" || ! -d "$destination" ]] ||
           [[ "$(plutil -extract CFBundleIdentifier raw "$destination/Contents/Info.plist" 2>/dev/null)" != "dev.ainotate.app" ]]; then
            echo "Refusing to replace an unrelated path at $destination." >&2
            return 1
        fi
        operation="swap"
    fi
    /usr/bin/swift - "$source" "$destination" "$operation" <<'SWIFT'
import Darwin

let args = CommandLine.arguments
let flags = args[3] == "swap" ? RENAME_SWAP : RENAME_EXCL
if renamex_np(args[1], args[2], UInt32(flags)) != 0 {
    perror("Failed to install ainotate.app")
    exit(1)
}
SWIFT
}

mkdir -p "$HOME/Applications"
install_stage=$(mktemp -d "$HOME/Applications/.ainotate.XXXXXX")
ditto "$app" "$install_stage/ainotate.app"
codesign --verify --strict "$install_stage/ainotate.app"
publish "$app" target/ainotate.app
publish "$install_stage/ainotate.app" "$HOME/Applications/ainotate.app"
