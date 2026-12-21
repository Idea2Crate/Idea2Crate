#!/usr/bin/env bash
# A release job signs exactly the CLI. Verification needs no private key.
set -euo pipefail
identity=FFB4C4DB898BF2983ECD1E46CE3A6E83FFA14A39
leaf_sha256=39d7377cf8426abc468cec3bb298e168ff6c51f4af932dcafdb7cd56c75b0932
identifier=org.idea2crate.i2app

[[ $# -eq 2 && ( "$1" == --verify || "$1" == --sign ) ]] || {
    echo "Usage: $0 {--verify|--sign} PATH_TO_I2APP" >&2
    exit 2
}
cli="$2"
[[ -f "$cli" && -x "$cli" && ! -L "$cli" && "${cli##*/}" == i2app ]]
umask 077
work="$(mktemp -d)"
keychain="$work/distribution.keychain-db"
original=()
cleanup() {
    status=$?
    if (( ${#original[@]} )); then
        security list-keychains -d user -s "${original[@]}" || status=1
    fi
    if [[ -f "$keychain" ]]; then security delete-keychain "$keychain" || status=1; fi
    rm -rf "$work" || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

if [[ "$1" == --sign ]]; then
    [[ "${GITHUB_ACTIONS:-}" == true && "${RUNNER_ENVIRONMENT:-}" == github-hosted &&
       "${GITHUB_REPOSITORY:-}" == Idea2Crate/Idea2Crate && "${GITHUB_REF:-}" == refs/heads/main &&
       "${GITHUB_EVENT_NAME:-}" == workflow_dispatch ]] || {
        echo "Signing requires a manual GitHub-hosted job on main" >&2
        exit 1
    }
    : "${MACOS_SELF_SIGNED_P12_BASE64:?Missing release identity}"
    : "${MACOS_SELF_SIGNED_P12_PASSWORD:?Missing release password}"
    codesign --verify --strict "$cli"
    password="$(openssl rand -hex 32)"
    printf '::add-mask::%s\n' "$password"
    printf '%s' "$MACOS_SELF_SIGNED_P12_BASE64" | base64 --decode -o "$work/identity.p12"
    unset MACOS_SELF_SIGNED_P12_BASE64
    # macOS 15 requires the keychain in the search list even with codesign --keychain.
    while IFS= read -r line; do
        line="${line#*\"}"
        original+=("${line%\"*}")
    done < <(security list-keychains -d user)
    (( ${#original[@]} > 0 ))
    security create-keychain -p "$password" "$keychain"
    security unlock-keychain -p "$password" "$keychain"
    security import "$work/identity.p12" -P "$MACOS_SELF_SIGNED_P12_PASSWORD" -k "$keychain" -x -T /usr/bin/codesign
    unset MACOS_SELF_SIGNED_P12_PASSWORD
    security set-key-partition-list -S apple-tool:,apple:,codesign: -k "$password" "$keychain" >/dev/null
    security find-certificate -p "$keychain" | openssl x509 -outform der -out "$work/import.der"
    echo "$leaf_sha256  $work/import.der" | shasum -a 256 -c -
    security list-keychains -d user -s "$keychain" "${original[@]}"
    codesign --force --keychain "$keychain" --sign "$identity" --identifier "$identifier" "$cli"
fi

codesign --verify --strict -R "=identifier \"$identifier\" and certificate leaf = H\"$identity\"" "$cli"
codesign --display --extract-certificates="$work/cert" "$cli"
echo "$leaf_sha256  ${work}/cert0" | shasum -a 256 -c -
