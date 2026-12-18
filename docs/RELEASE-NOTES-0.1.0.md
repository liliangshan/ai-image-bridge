# AI Image Bridge v0.1.0

First community release. A local desktop proxy that replaces inline Base64 images with signed HTTPS links. It listens only on `127.0.0.1`, starts no listeners on first launch, and never translates between protocols.

## Downloads

| Platform | Installer |
|---|---|
| macOS Apple Silicon | `macos-aarch64.dmg` |
| macOS Intel | `macos-x86_64.dmg` |
| Windows x64 | `windows-x86_64.exe` |
| Linux amd64 (Debian/Ubuntu) | `linux-x86_64.deb` |
| Linux arm64 (Debian/Ubuntu) | `linux-aarch64.deb` |

Verify the download with `SHA256SUMS` before installing.

## Signing

- **macOS**: self-signed with the project's fixed community certificate (`AI Image Bridge Community Signing`). It is **not notarized by Apple**. Only after verifying the checksum, open System Settings → Privacy & Security → Open Anyway for the blocked app. Do not disable Gatekeeper or install a root certificate.
- **Windows and Linux**: unsigned. Clear SmartScreen warnings only for a checksum-verified copy.
- **In-app updates**: release manifests are signed with the project's Ed25519 update key; the app verifies the manifest and installer before launching them.

## Included

- Multiple named local listeners with per-port enable, image conversion switches and independent upstream URLs.
- Chat Completions, Responses and Messages transformed in place; other API paths forwarded unchanged.
- Inline Base64 image detection, SHA-256/MD5 caching, signed URL renewal and scheduled cleanup.
- AWS S3, S3-compatible, Tencent COS and Alibaba Cloud OSS adapters; credentials stay encrypted on the device. The single application master key lives in the OS credential store.
- Offline encrypted configuration export/import: recipient public key files (`.aibpub`), encrypted `.aib` packages, drag-and-drop import with confirmation, rollback to the pre-import backup. Imported credentials cannot be exported again.
- Seven languages plus Follow system, custom dropdowns, rule editing dialogs and the ZoneCode banner.
- Native tray controls, opt-in launch at login, opt-in listener restoration.

## Known limits

- Storage providers and live model forwarding were verified only against local fixtures, never live accounts.
- Windows installation, Credential Manager, login registration and Authenticode removal, and native macOS drag-and-drop and tray menu actions have not been verified on physical platforms in this release.
- In-app updater expects future releases to publish the same asset names under `v<version>`.

## Rollback

Keep the previous installer and a copy of the closed profile. Imported or upgraded profiles are not automatically downgraded; restore the matching backup. See [release guidance](RELEASE.md#upgrade-and-recovery-checklist).
