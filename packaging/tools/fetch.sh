#!/usr/bin/env bash
# Puts the programs cargo-packager runs in its tools folder, each checked against the SHA-256
# pinned in SHA256SUMS beside this script, and prints the environment packaging needs:
#
#   packaging/tools/fetch.sh appimage ~/.cache/.cargo-packager >> "$GITHUB_ENV"
#   packaging/tools/fetch.sh nsis "$LOCALAPPDATA/.cargo-packager" >> "$GITHUB_ENV"
#
# cargo-packager downloads only the tools its folder lacks, and it checks two of them. One came
# from a release whose files are replaced in place, so a package could change with no change
# here. The names and folders below are the ones cargo-packager 0.11.8 looks for, in
# `package/appimage/mod.rs` and `package/nsis/mod.rs` of its source; compare them when
# .github/actions/cargo-packager moves to another version.
set -euo pipefail

usage() {
    echo "usage: $0 appimage|nsis <cargo-packager's tools folder>" >&2
    exit 2
}
here=$(cd "$(dirname "$0")" && pwd)

# fetch <file name in SHA256SUMS> <destination>
fetch() {
    local file=$1 destination=$2 pinned url actual
    read -r pinned url < <(awk -v end="/$file" \
        'substr($2, length($2) - length(end) + 1) == end' "$here/SHA256SUMS") || {
        echo "no checksum for $file in $here/SHA256SUMS" >&2
        exit 1
    }
    # The same retries as packaging/duckdb/fetch.sh, which says why.
    curl -fsSL --retry 8 --retry-all-errors -o "$destination.part" "$url"
    actual=$(sha256sum < "$destination.part" | cut -d' ' -f1)
    if [[ "$actual" != "$pinned" ]]; then
        rm -f "$destination.part"
        echo "checksum mismatch for $url: expected $pinned, got $actual" >&2
        exit 1
    fi
    mv "$destination.part" "$destination"
}

appimage() {
    local tools=$1/AppImage
    mkdir -p "$tools"
    fetch AppRun-x86_64 "$tools/AppRun-x86_64"
    fetch linuxdeploy-x86_64.AppImage "$tools/linuxdeploy-x86_64.AppImage"
    fetch linuxdeploy-plugin-appimage-x86_64.AppImage "$tools/linuxdeploy-plugin-appimage.AppImage"
    fetch runtime-x86_64 "$tools/runtime-x86_64"
    # appimagetool refuses an AppDir whose AppRun some users can't execute. cargo-packager
    # copies AppRun there with `cp`, which keeps only the bits the umask allows, so from the
    # mode 0764 it saves its own download with, the AppDir's would be 0744.
    chmod 755 "$tools"/*
    echo "PACKAGER_TOOLS=$tools"
    # The program at the start of every AppImage, which mounts and starts the rest. Without
    # this, appimagetool downloads whichever build of it is newest.
    echo "LDAI_RUNTIME_FILE=$tools/runtime-x86_64"
}

nsis() {
    local tools=$1/NSIS unpacking=$1/unpacking plugins
    mkdir -p "$unpacking"
    fetch nsis-3.09.zip "$unpacking/nsis.zip"
    fetch NSIS-ApplicationID.zip "$unpacking/application-id.zip"
    # 7-Zip rather than unzip, which not every Windows image of GitHub's has.
    7z x -y -bd -o"$unpacking" "$unpacking/nsis.zip" > /dev/null
    7z x -y -bd -o"$unpacking/application-id" "$unpacking/application-id.zip" > /dev/null
    mv "$unpacking/nsis-3.09" "$tools"
    plugins=$tools/Plugins/x86-unicode
    cp "$unpacking/application-id/ReleaseUnicode/ApplicationID.dll" "$plugins/"
    fetch nsis_tauri_utils.dll "$plugins/nsis_tauri_utils.dll"
    rm -rf "$unpacking"
    echo "PACKAGER_TOOLS=$tools"
}

[[ $# -eq 2 ]] || usage
case "$1" in
    appimage | nsis) "$1" "$2" ;;
    *) usage ;;
esac
