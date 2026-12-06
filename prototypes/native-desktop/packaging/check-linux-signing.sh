#!/usr/bin/env bash
set -euo pipefail

package_source=${1:?Pass the tested Debian package}
stage=$(mktemp -d)
export GNUPGHOME="$stage/signer"
cleanup() {
  gpgconf --kill gpg-agent || true
  rm -rf -- "$stage"
}
trap cleanup EXIT
mkdir -m 700 "$GNUPGHOME"
gpg --batch --pinentry-mode loopback --passphrase '' --quick-generate-key 'Arc signing test' ed25519 cert 1d
fingerprint=$(gpg --batch --with-colons --list-keys 'Arc signing test' | awk -F: '$1=="fpr" && !found {print $10; found=1}')
gpg --batch --pinentry-mode loopback --passphrase '' --quick-add-key "$fingerprint" ed25519 sign 1d
gpg --batch --armor --export "$fingerprint" > "$stage/public.asc"

helper="$(dirname "$0")/sign-linux-package.py"
package="$stage/arc-preview.deb"
cp -- "$package_source" "$package"
check() {
  python3 "$helper" "$1" "$package" --public-key "$stage/public.asc" --fingerprint "$2"
}
reject() {
  if check "$@"; then
    echo "Expected package signing check to fail"
    exit 1
  fi
}
check sign "$fingerprint"
check verify "$fingerprint"
reject sign "$fingerprint"
reject verify 0000000000000000000000000000000000000000
printf x >> "$package"
reject verify "$fingerprint"

cp -- "$package_source" "$package"
rm -- "$package.asc"
gpg --batch --local-user "$fingerprint" --textmode --armor --detach-sign "$package"
reject verify "$fingerprint"
