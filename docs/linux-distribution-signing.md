# Linux distribution signing

After the commercial UI and UX and final product validation are complete, sign the exact Debian package that passed Linux release acceptance. Keep release signing in the maintainer's release environment with the OpenPGP private key available to GnuPG and stage the package in a directory controlled by the maintainer. Publish the verified `.deb` and its detached `.deb.asc` together after release approval.

## Sign the package

Export the release public key. Use the complete primary-key fingerprint, including when a signing subkey performs the signature.

```sh
gpg --armor --export "$ARC_RELEASE_FINGERPRINT" > arc-release-public.asc
python3 prototypes/native-desktop/packaging/sign-linux-package.py sign "$ARC_DEB" \
  --public-key arc-release-public.asc --fingerprint "$ARC_RELEASE_FINGERPRINT"
```

The signing command verifies the candidate signature with the supplied public key before writing the adjacent `.asc` file. It fails if that file already exists. The script uses the maintainer's GnuPG key and agent for signing.

## Verify before publishing or installing

Obtain the release primary-key fingerprint from an independently trusted maintainer channel. Carry that expected fingerprint into verification even if you download the public key alongside the package.

```sh
python3 prototypes/native-desktop/packaging/sign-linux-package.py verify "$ARC_DEB" \
  --public-key arc-release-public.asc --fingerprint "$ARC_RELEASE_FINGERPRINT"
```

Verification uses an isolated keyring and checks that the signature covers the installer bytes and belongs to the expected key. Verify the final release package again immediately before publication. Install the same verified file. Preview PR jobs continue to produce test artifacts. A public release still needs an approved distribution key, publication of the signed package, and the remaining Linux acceptance evidence.
