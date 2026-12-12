#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

identity=$(security find-identity -v -p codesigning | awk -F '"' -v requested="${AINOTATE_SIGN_ID:-}" '
    $2 ~ /^Apple Development: / {
        split($1, fields, " ")
        hash = fields[2]
        if (!found && (requested == "" || requested == $2 || tolower(requested) == tolower(hash))) {
            print hash
            found = 1
        }
    }
')
if [[ -z "$identity" ]]; then
    echo "A valid Apple Development identity is required. Set AINOTATE_SIGN_ID to its full name or SHA-1 hash." >&2
    exit 1
fi

host_target=$(rustc --version --verbose | awk '$1 == "host:" {print $2}')
cargo build --release --locked --bin ainotate --target "$host_target" --target-dir target
build_stage=$(mktemp -d target/.ainotate.XXXXXX)
install_stage=""
cleanup() {
    rm -rf "$build_stage"
    if [[ -n "$install_stage" ]]; then rm -rf "$install_stage"; fi
}
trap cleanup EXIT

app="$build_stage/ainotate.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "target/$host_target/release/ainotate" "$app/Contents/MacOS/ainotate"
cp bundle/Info.plist "$app/Contents/Info.plist"
cp bundle/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"
codesign --force --sign "$identity" "$app"
codesign --verify --strict -R='anchor apple generic and certificate leaf[subject.CN] = "Apple Development: "*' "$app"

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

install_dir="$HOME/Applications"
if [[ -L "$install_dir/ainotate.app" && "$(readlink "$install_dir/ainotate.app")" == "/Applications/ainotate.app" ]]; then
    install_dir="/Applications"
fi
mkdir -p "$install_dir"
install_stage=$(mktemp -d "$install_dir/.ainotate.XXXXXX")
ditto "$app" "$install_stage/ainotate.app"
codesign --verify --strict "$install_stage/ainotate.app"
publish "$app" target/ainotate.app
publish "$install_stage/ainotate.app" "$install_dir/ainotate.app"
