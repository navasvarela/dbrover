#!/usr/bin/env bash
# Signs update packages with the key whose public half DbRover checks them against, and writes
# each signature beside its package, as <package>.sig:
#
#   UPDATE_SIGNING_KEY=… UPDATE_SIGNING_KEY_PASSWORD=… \
#     packaging/signing/sign-updates.sh <public key> <package>…
#
# Keys and signatures are the base64 of minisign's own files, the form cargo-packager gives
# them and the updater reads. It signs with the distribution's minisign rather than
# `cargo packager signer`, which would mean compiling cargo-packager and its few hundred
# dependencies where the key is.
set -euo pipefail

if [[ $# -lt 2 ]]; then
    echo "usage: $0 <public key> <package>..." >&2
    exit 2
fi
: "${UPDATE_SIGNING_KEY:?is not set}" "${UPDATE_SIGNING_KEY_PASSWORD?is not set}"

# minisign wants the key alone, the second line of its public key file.
public_key=$(printf '%s' "$1" | base64 -d | sed -n 2p)
shift

for package in "$@"; do
    # The comment is signed with the package, so the name in it, which has the version, can't be
    # changed without the key.
    comment=$(printf 'timestamp:%s\tfile:%s' "$(date +%s)" "$(basename "$package")")
    printf '%s\n' "$UPDATE_SIGNING_KEY_PASSWORD" | minisign -S \
        -s <(printf '%s' "$UPDATE_SIGNING_KEY" | base64 -d) \
        -t "$comment" -x "$package.minisig" -m "$package"
    # A signature by a key that isn't the app's would make a release nobody can update to.
    minisign -V -P "$public_key" -x "$package.minisig" -m "$package"
    base64 < "$package.minisig" | tr -d '\n' > "$package.sig"
    rm "$package.minisig"
done
