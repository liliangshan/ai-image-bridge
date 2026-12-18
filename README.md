# AI Image Bridge

**Community release v0.1.0.** [Release notes](docs/RELEASE-NOTES-0.1.0.md) · [Release verification](docs/RELEASE.md) · [Development](docs/DEVELOPMENT.md) · [UI checks](docs/UI-ACCEPTANCE.md)

AI Image Bridge is a Rust desktop app that listens only on `127.0.0.1`. Each named listener forwards one local port to a trusted HTTPS base URL. It preserves Chat Completions, Responses and Messages rather than translating between them. With explicit storage approval it can replace supported inline images with temporary HTTPS links. Reuse can reduce repeated uploads, not guarantee lower token usage or faster inference.

## macOS community builds

Community builds are self-signed, not Apple-notarized. Verify the download against a trusted checksum and the expected signing identity before opening it. Drag the app from the DMG into Applications. If macOS reports an unidentified developer, only for a verified copy use System Settings → Privacy & Security → Open Anyway after the first launch attempt. Do not disable Gatekeeper, install a root certificate, or override a malware or damage warning. Managed Macs may block this option.

The community build uses the standard profile, not the Dev profile. Back up existing settings before switching channels. A change from a different signer can trigger Keychain authorization. [Maintainer signing instructions](docs/RELEASE.md#community-signing).

## Getting started with a verified build

1. Follow the [installation checks](docs/RELEASE.md#installation-and-first-launch). No CLI is required for end users. First launch should show settings with no running ports.
2. Add a rule, select a free port and enter a trusted upstream. Keep model credentials in your client. Start the rule and copy the local base address: `http://127.0.0.1:17890/v1` for Chat or Responses, `http://127.0.0.1:17890` for Messages. Substitute your port. Never expose the listener through a tunnel.
3. Optional: configure a dedicated private storage prefix, test permissions, review the destination and enable uploads. Anyone holding a signed link can fetch it until expiry. Expiration does not delete the object. Use Stop rather than inline fallback if conversion failure must block forwarding.
4. Stop individual rules or choose Quit from the tray. Closing to tray, launch at login and restoring listeners are separate preferences. Disable login launch before uninstalling.

The encrypted profile lives in `~/.ai-ImageBridge/`. Keep the original OS credential accessible. Read [upgrade and recovery guidance](docs/RELEASE.md#upgrade-and-recovery-checklist) before moving or downgrading a profile.

## Offline configuration transfer

The recipient saves a `.aibpub` public key from Configuration transfer. Verify its contents with the recipient before selecting it for encrypted export. Deliver the `.aib` file offline. Only import files from trusted sources: encryption does not identify the sender. Inspect all upstream URLs and bucket settings before confirming replacement. Retest and approve the imported destination before uploading. The OS vault stores only the local application master; the encrypted configuration stores the active provider credentials. Use scoped, revocable credentials. A recipient controlling the machine can recover runtime secrets.
