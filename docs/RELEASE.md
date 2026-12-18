# Release candidate verification

**Decision: community release v0.1.0.** The release workflow builds on five GitHub-hosted runners from the merged `main` branch and publishes checksummed installers. macOS packages are self-signed with the project's fixed community identity and are not notarized; Windows and Linux packages are unsigned. In-app update manifests are verified with the pinned Ed25519 key. The table below records what is verified and what remains a known limit — it is not verification of the unverified areas.

The earlier pre-release review was performed on a working tree based on `7da1c01` with untracked source, lockfile and workflow files. That snapshot was not reproducible release-revision evidence.

| Gate | Result and required follow-up |
|---|---|
| Local Rust | Formatting, strict all-target Clippy and 72 workspace tests passed using locked offline dependencies. This includes temporary-profile and simulated rollback tests. |
| Browser | Seven scripts passed in Chrome 158.0.8127.108. [Screenshots and scope](UI-ACCEPTANCE.md#r24--browser-pass-packaged-checks-blocked). |
| macOS | Blocked: existing bundle is outdated, ad hoc and has no team ID. No fixed development identity was configured. A previous blank window requires a fresh signed clean-profile smoke test. |
| Windows | Not run: installation, Credential Manager, Authenticode, login, tray and removal need an isolated Windows runner. |
| Hosted packages and updates | Not verified: clean native builds, notarization, stable identity across upgrades, signed distribution metadata, real installer launch and downgrade. |
| Storage and models | [Storage evidence](REMEDIATION.md) is offline only for AWS, both custom S3 styles, COS and OSS. [Model measurements](#r26-loopback-measurements) use loopback only. No live verification was authorized. |

Do not promote a checklist completion to release approval. Require a frozen clean revision, no unresolved P0/P1 issues, all mandatory checks repeated on its installers, authorization for live integrations and explicit release approval.

## Installation and first launch

This is a local test candidate, not a notarized installer. For a future verified macOS build, quit the previous version, back up `~/.ai-ImageBridge/` and keep the previous app. Copy the verified `.app` into Applications and open it from Finder. Do not bypass macOS security warnings. Confirm that settings render and no listeners are active before changing your client. If the window is blank, leave the client unchanged and follow the rollback instructions.

On Windows, compare the NSIS installer SHA-256 with the trusted release manifest, verify the expected Authenticode publisher and timestamp, then install for the current user. On macOS verify the DMG checksum, Developer ID, notarization and Gatekeeper assessment. Never bypass warnings. Test both platforms using a disposable OS account and a fresh profile. Verify settings render, a second launch does not duplicate listeners, two ports operate independently, closing to tray preserves streaming, and Quit releases both sockets. Repeat after an in-place upgrade.

## Upgrade and recovery checklist

1. Wait for streams to finish, stop listeners, disable login launch and quit. Retain the trusted prior installer and a private, complete copy of the closed profile. Preserve the original OS master credential. Settings export excludes credentials and approvals and is not a full backup.
2. Verify package signatures and checksums before upgrading. On first open verify the rule destinations, encrypted settings and cleanup records. For portable transfers, preview conflicts and removed ports before confirming. `before-import.json` holds the most recent encrypted pre-import settings. Preview rollback before applying it. Retest storage and explicitly approve uploads; re-enable listener restoration only if intended.
3. Grant PUT, GET and HEAD only for the chosen prefix. Grant DELETE only for managed cleanup. Clearing local links retains ownership records. Review remote count and bytes separately; retry failed deletions only after a new preview. Never delete a bucket or entire prefix as a recovery step.
4. If the upgrade fails, leave clients disconnected, quit and preserve the failed profile separately. Install the verified previous version with its matching pre-upgrade profile under the same OS account. Do not mix schema versions or regenerate a missing key. If the profile cannot decrypt, stop and recover the original credential through approved OS recovery. Confirm a clean launch and two-port smoke test before reconnecting clients. Actual binary downgrade is still unverified.

## Configuration after the launch issue is fixed

1. Leave **Follow system** selected or choose a language. Add a rule with a name, a free local port and a trusted HTTPS upstream base URL. Keep model API keys in the client. Never put secrets in a URL.
2. Start each rule independently. Copy `http://127.0.0.1:17890/v1` for Chat Completions or Responses, or `http://127.0.0.1:17890` for Messages, substituting the saved port. Use a second port for another upstream. The bridge does not translate protocols.
3. Start with uploads disabled. With approval, use a private test bucket and restricted credentials. Set the region, bucket and prefix, and for custom S3 set the HTTPS endpoint and addressing style. Use a COS bucket with APPID or an OSS region such as `oss-cn-hangzhou`. Test connection, save, then explicitly enable uploads. The test uploads a synthetic image and may incur charges.
4. Signed URLs are readable by anyone who has the link for its lifetime (10–1440 minutes). Expiry does not delete the object. Set a bucket lifecycle rule; do not rely on unverified desktop cleanup scheduling. Choose `inline` to send the untouched request once on upload failure or `stop` to return 502 without forwarding.
5. The encrypted settings and image index are `~/.ai-ImageBridge/config.json` and `images.json`. The master key stays in the OS credential store. Keep the key and files together when planning recovery; copying JSON alone cannot restore access.

## Legacy upgrade and recovery

Quit all old instances. Back up the entire profile privately and ensure you can re-enter the original storage credentials before upgrading. The macOS importer reads legacy TOML, its app-owned credential reference and SQLite metadata. It disables uploads until a fresh connection test, save and explicit approval. Imported image rows retain their scope, object identity and protection deadlines. MD5 and signed links are populated only after verifying matching image bytes.

The encrypted `migration-v1.json` journal supports restart. Both encrypted snapshots must reopen and match before archiving `config.toml.bak` and `cache.sqlite3.bak` and retiring the matching provider credential. Treat backups as sensitive legacy data. If interrupted, keep every file and restart the same build. If a credential is missing, restore it through the previous version. If SQLite sidecars exist, close the old database cleanly; do not discard sidecars. Never overwrite conflicting snapshots or backups manually.

For a downgrade, quit both versions, preserve the complete current directory separately and restore the pre-upgrade backup. Alternatively, copy both `.bak` files to a separate empty profile under their original names. Re-enter the old provider key if it was retired. Do not mix the old profile with the new journal or delete the master key.

**Live services not tested:** AWS S3, custom S3-compatible storage (both addressing styles), Tencent COS, Alibaba Cloud OSS and live model endpoints. No real cloud credentials were used.

## Rollback

Restore each client's original upstream URL first. Stop the listeners and quit the app. If settings are inaccessible, quit from macOS. Keep a copy of the candidate profile, then restore the prior app and its matching profile backup while the app is closed. Re-enter and retest credentials if the prior Keychain reference is missing. Verify a direct text request before re-enabling uploads. For a first installation with no prior version, keep clients on their original URLs. Removing the app does not revoke signed links or delete cloud objects.

## Historical verification results (not release approval)

Formatting, strict all-target Clippy and all 27 workspace tests passed. Chrome preview at 320×640 passed seven language switches, a long URL, simulated listener start and the conditional storage form. Native startup failed: the clean profile was created but the window remained blank and System Events returned -1719. Retest native startup, copied URLs, metrics, language switching during SSE and shutdown before distribution.

Run `cargo test --test fixtures release_comparison -- --nocapture` to repeat the loopback test. Each case sent the same Responses JSON with a 666-byte PNG. The timer ran from sending the request to receiving the first SSE event.

| Case | Upstream JSON bytes | Mock storage payload bytes | First event (ms) |
| --- | ---: | ---: | ---: |
| Direct | 1016 | 0 | 0.883 |
| Cold | 177 | 666 | 1.793 |
| Warm | 177 | 0 | 0.562 |

One local test-profile run, not a production benchmark. Storage bytes are inferred from upload count × fixture length. The mock uses a short URL and does not simulate cloud latency, image downloads or model inference. Headers, TLS and local client-to-bridge traffic are excluded. The cold path took longer; the warm path avoided the repeat upload.

### Native package checks (R22)

The native workflow builds test-only DMG and NSIS artifacts. Signed runs require manual dispatch on protected main after checks pass. Configure required reviewers and branch restrictions for signing-macos-15 and signing-windows-2022. Both need P12 (base64) and P12_PASSWORD secrets. macOS also requires APPLE_ID and APPLE_PASSWORD secrets plus APPLE_TEAM, APPLE_FINGERPRINT and APPLE_POLICY variables. Windows requires WINDOWS_FINGERPRINT. Verify SHA256SUMS and build.json against the intended commit before installation. No release job is included.

Local checks only: YAML parsing, permissions, locked metadata, missing signer refusal and synthetic checksum comparison. Neither hosted builds nor signing and notarization have been executed.

### Update verification

Pin BRIDGE_UPDATE_PUBLIC_KEY at build time (standard Base64 of a 32-byte Ed25519 public key). Without a pin the updater fails closed. The offline signing key must remain outside the application. For each vVERSION tag, retain both current and previous installers and manifests named OS-ARCH.exe or OS-ARCH.dmg and OS-ARCH.json. Sign the exact UTF-8 JSON payload (version, target, notes, signature) and encode payload and detached signature as Base64 in the outer JSON. The inner signature covers the UTF-8 prefix `ai-image-bridge:OS-ARCH:VERSION` followed by LF and exact installer bytes. Installation opens the verified native installer; the user completes installation. Local tests use temporary files and a simulated launcher.

### R26 loopback measurements

`cargo test --offline --locked --test forward_probe -- --nocapture` on macOS, unoptimized, 20 samples per cell. Each iteration used the same three GIF slots (two distinct images), direct first, then a new temporary index and finally a warm request on the other port. The two listeners alternated roles. Each request produced exactly one POST on its original path. Timing runs from request send to the first complete mock SSE event, excluding fixture setup. Median / nearest-rank p95 in microseconds; sizes are upstream JSON body bytes, excluding headers.

| Path | Direct bytes; µs | Cold bytes; µs | Warm bytes; µs |
|---|---:|---:|---:|
| /v1/chat/completions | 65960; 193 / 484 | 446; 64017 / 67169 | 446; 5262 / 8308 |
| /v1/responses | 65939; 188 / 290 | 425; 64738 / 67405 | 425; 4692 / 5399 |
| /v1/messages | 65999; 189 / 282 | 464; 63878 / 66526 | 464; 5240 / 5566 |

Cold: two mock PUTs totaling 32842 bytes per request. Direct and warm: zero PUTs. No verification HEAD or GET traffic in these fresh-link samples. Mock URL lengths and in-memory storage do not model provider network costs. Separate transport, policy and fixture suites passed 16 tests including error passthrough, cancellation and backpressure.

Not verified: real model image retrieval, visual marker recognition, provider-specific multi-turn and tool behavior, WAN latency, billing or inference speed. No live model or cloud calls were authorized or made.

## Community signing

This separate local channel is not Apple Developer ID distribution. With Homebrew OpenSSL 3+ and Tauri CLI v2 installed, use `python3 -I scripts/community.py build` (set TAURI_BIN to the Tauri executable if not using cargo-tauri). The first maintainer has already initialized the identity. Never run init for a rebuild. Back up the entire private `~/.ai-image-bridge-signing/` directory using encrypted offline storage. The passphrase file is stored alongside both private keys for unattended local signing; protect this directory as a single secret. Do not sync it, commit it or share it. Only the public pins in scripts/community-public.json belong in source control. Use only trusted code on the signing host.

Verify the designated requirement and certificate fingerprint on every build. Keep the same identifier and certificate across updates. Verify repeated Keychain access under a disposable account before distribution. Retain the previous tagged assets for rollback. The three outputs under target/community/VERSION are local artifacts, not a release. Never replace an already distributed tag. No Apple trust or notarization is implied.
