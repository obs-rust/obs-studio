# macOS signing policy

How OBS-Studio-Rust release builds for macOS are signed and notarized, and
the rules that keep the credentials safe. Background: #2383, #2424, #2430.

## What gets signed

- **Releases only.** `release-rust.yaml` signs with the Developer ID and
  notarizes every build in `obs-rust/obs-studio`: daily betas, stable
  releases, `repair` and `verify_only` dispatches.
  PR, fork and merge-queue builds are ad-hoc signed (`-`) and never see the
  secrets.
- **Built on Linux, signed on a Mac.** The arm64 app is cross-built on Linux
  (`ci/macos_app_build.py`, ad-hoc signed by `ld64.lld`). One short macOS job,
  `macos_sign` (`ci/macos_sign.py`), is the only job that modifies an
  artifact and it compiles nothing: it verifies the tarball, signs every
  `sign-manifest.json` entry inside-out with `codesign --timestamp --options
  runtime` (`--entitlements <file>` where the manifest lists one,
  `--preserve-metadata=entitlements` for Sparkle and CEF), checks that the
  main executable carries `frontend/cmake/macos/entitlements.plist`, builds the
  DMG with `.github/scripts/utils.zsh/create_diskimage`, and signs it. Apple's
  tools only (`codesign`, `hdiutil`, `notarytool`, `stapler`, `spctl`): no
  `rcodesign` or other third-party signer. A new prebuilt framework with
  nested code gets a manifest rule in `cmake/macos/bundle.cmake`. The x86_64
  app still builds and signs on a Mac until #7126.
- **The unsigned DMG is another one.** Nightly, push and `Seeking Testers`
  builds of `build-project.yaml`, and releases of a fork, get a DMG that
  `ci/macos_dmg.py` makes on Linux (#7128), arm64 only until #7126. It is
  never signed, notarized or published by `obs-rust/obs-studio` as a release:
  those DMGs come only from `macos_sign`. The Linux step reads its finished
  image back and fails when an entry, a mode or a symlink is missing;
  `ci/macos_dmg_check.py` repeats that on a Mac with `hdiutil verify` and
  `hdiutil attach`.
- **Everything inside the bundle.** Xcode's sign-on-copy signs only the top
  level of each embedded framework, so the manifest lists every code item and
  the job requires `codesign --verify --strict --deep` before the DMG.
- **Notarize, then staple.** The DMG goes to `notarytool submit --wait`
  and `stapler staple`. On failure the script prints Apple's notary log, so
  the reason is in the CI output.

## An unsigned release is a failed release

A tagged release whose macOS jobs do not report `codesign: true` and
`notarize: true`, or whose DMG fails `spctl --assess` or
`stapler validate`, is not published. Do not ship it with a "right-click,
Open" or `xattr -d com.apple.quarantine` workaround in the notes.

## Secrets

Repository secrets on `obs-rust/obs-studio`, read only by
`.github/actions/setup-macos-codesigning`:

| Secret | What |
| --- | --- |
| `MACOS_SIGNING_IDENTITY` | `Developer ID Application: <name> (<team>)` |
| `MACOS_SIGNING_CERT` | base64 of the `.p12` (exported with `-legacy` so `security import` reads it) |
| `MACOS_SIGNING_CERT_PASSWORD` | the `.p12` password |
| `MACOS_NOTARIZATION_USERNAME` | Apple ID that notarizes |
| `MACOS_NOTARIZATION_PASSWORD` | app-specific password for that Apple ID |

- They are org secrets, read by `macos_sign` (environment `bouf`, as `build`
  was) through `.github/actions/setup-macos-codesigning`.
  `MACOS_SIGNING_PROVISIONING_PROFILE` is not set, and `ci/macos_sign.py`
  refuses to sign if it is, because a Linux-built app embeds no profile.
- Set them with `gh secret set` reading from stdin or a prompt. Never paste
  a value into an issue, PR, chat or log.
- The private key and `.p12` are kept offline by the account holder. The
  app-specific password is not stored anywhere but the secret; if it is
  lost, make a new one.
- A value that was ever shown in plain text (a chat, a log, a screenshot)
  is compromised: revoke it and set a new one the same day.

## Rotation and expiry

- **Developer ID certificate:** valid five years (the current one expires
  2027-11-24). Make the replacement at least 30 days before, from a new CSR,
  and update `MACOS_SIGNING_CERT`, `MACOS_SIGNING_CERT_PASSWORD` and
  `MACOS_SIGNING_IDENTITY` together. Builds already notarized stay valid
  after the certificate expires.
- **App-specific password:** rotate yearly, and whenever someone with
  access leaves.
- **Apple Developer Program membership:** renews yearly. If it lapses,
  notarization stops and releases fail by the rule above.
- After any change, run `release-rust.yaml` with `verify_only=true` and
  check both macOS jobs report `Accepted` before the next tag.
