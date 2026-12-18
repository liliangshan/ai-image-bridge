# AI Image Bridge development guide

**Status: development working tree; release blocked.** The bridge replaces inline images with publicly reachable, time-limited HTTPS links. It reduces repeated uploads without translating protocols. It does not promise faster inference or lower token usage.

## Reproducing the release checks

Use Rust 1.94 with rustfmt and Clippy, Tauri 2 prerequisites for the host, Node 22, Chrome and Playwright. Keep Cargo.lock under version control. Use `cargo fmt --check`, `cargo clippy --offline --locked --all-targets -- -D warnings` and `cargo test --offline --locked --workspace` after fetching locked dependencies. Run each `tests/*.cjs` with Node. The acceptance script needs the sibling reference project at `../../tools/claude-code-config-helper-new/media`. Browser fixtures are not packaged-app tests.

Use a disposable OS account with an isolated credential store, not just a temporary HOME. For macOS configure a stable development identity, team and reviewed policy fingerprint before `python3 scripts/sign_macos.py dev`. Do not use an ad hoc signature for credential tests. Run the Windows credential lifecycle test only in an isolated Windows profile. Retain the exact commit, lock hash, installer hashes, signature checks and screenshots with each run. See [release gates](RELEASE.md) before using native installers.

## Settings and localization

Use `claude-code-config-helper-new` as the reference for settings layout, field order, validation, interaction states and forwarding behavior. Match `media/cloudStorageSettings.js`, `src/cloudStorage/settingsText.ts` and `src/cloudStorage/config.ts`. Replace editor-specific APIs with desktop equivalents; do not import the extension's data or require it at runtime.

Support exactly seven translations: English (`en`), Simplified Chinese (`zh-cn`), Traditional Chinese (`zh-tw`), Japanese (`ja`), Korean (`ko`), French (`fr`) and German (`de`).

- **First launch:** default to **Follow system** (`auto`). Resolve the OS display language before rendering the first screen. Fall back to English if no supported language matches. Store `auto`, not the resolved language, so subsequent launches reflect OS language changes.
- **Manual selection:** list **Follow system** first, followed by the seven languages in their native names. Apply the chosen language immediately without restarting the listener or losing edits. Save the choice in `~/.ai-ImageBridge/config.json`; it overrides the OS language across launches until the user selects **Follow system** again.

Localize labels, help, placeholders, validation, confirmation dialogs, connection tests, cleanup notices and relay status. Never translate upstream payloads or errors.

Use the reference's test → save → enable flow. Test a synthetic image under `_probe/` only on explicit action; warn about charges, allow cancellation, and show progress, success, timeout or failure. Changing credentials or storage invalidates verification. Require a successful retest and save before re-enabling. Never display saved secrets. Keep the proxy usable with uploads disabled: forward the original request without contacting storage.

## User workflow

1. Open the desktop app. A bundled webview shows settings without requiring a terminal or a separate web server. The proxy starts stopped on first launch.
2. Add a named forwarding rule for each upstream. Each rule maps one unique local port (first suggestion: `17890`) to one upstream base URL. Configure shared image storage separately. Require explicit consent before enabling uploads: anyone with the signed link can read the image until expiry.
3. On save, display all rules together with their name, port, sanitized upstream, status and read-only **Local Base URL** values. Give each URL its own **Copy** button and localized success or failure feedback. Copy only the complete local address, never credentials or upstream query parameters. Keep model credentials in the client.
4. Start, stop, edit or remove each rule independently. Multiple rules can run simultaneously. Reject duplicate ports and ports outside 1–65535. If a port is occupied, show the error on that row without stopping other listeners or silently changing ports. Quitting stops all listeners.

| Rule | Upstream | Chat Completions / Responses base URL | Messages base URL |
| --- | --- | --- | --- |
| Primary | `https://gateway.example/v1` | `http://127.0.0.1:17890/v1` | `http://127.0.0.1:17890` |
| Secondary | `https://second.example/v1` | `http://127.0.0.1:17891/v1` | `http://127.0.0.1:17891` |

Derive addresses from the saved port. These are loopback addresses, not LAN endpoints. Route by the accepting listener only; never fail over to another rule. Show upload count, cache hits, original and forwarded body sizes, and the last sanitized error.

## Proposed Rust modules

| Module | Responsibility |
| --- | --- |
| `app` | Tauri desktop shell, packaged UI, native settings commands and listener lifecycle |
| `config` | Authenticated encrypted JSON, atomic writes and one application master key |
| `proxy` | Tokio/Axum listener and reqwest upstream streaming client |
| `protocol` | Three adapters that locate image fields and apply replacements |
| `images` | Bounded Base64 decoding, MIME checks, SHA-256 grouping and upload scheduling |
| `storage` | Object upload, existence checks and signed HTTPS GET links |
| `cache` | Encrypted JSON image index, in-memory links and concurrent deduplication |

The reference project `claude-code-config-helper-new/src/cloudStorage/` separates discovery (`scan.ts`), replacement (`rewrite.ts`) and storage coordination (`service.ts`, `inflight.ts`, `signedUrlCache.ts`). Reuse that separation. Its scanner handles Messages images and nested tool results; implement the OpenAI adapters separately. Do not depend on the editor extension at runtime.

## Forwarding contract

Bind only to `127.0.0.1`. Do not expose a host setting, wildcard listener or HTTP management routes. Reject unexpected Host headers and browser-origin requests. Loopback does not authenticate other local processes; assume a trusted single-user machine for the MVP.

Accept JSON POSTs on the three paths below. Reject unknown routes (404), other methods (405), unsupported encodings (415), malformed JSON (400) and bodies over the configured limit (413). Never use a request parameter to select the upstream host.

| Endpoint | Recognized location | Replacement |
| --- | --- | --- |
| `/v1/chat/completions` | `messages[].content[]` with `type: image_url` | Replace `image_url.url` only; preserve `detail`. |
| `/v1/responses` | `input[].content[]` or `input[].output[]` for `function_call_output`, with `type: input_image` | Replace the `image_url` string only. Leave `file_id` alone. |
| `/v1/messages` | `messages[].content[]` and nested `tool_result.content[]` with `type: image` | Replace the entire Base64 `source` with `{"type":"url","url":"https://…"}`. Preserve sibling fields. |

For OpenAI, match only `data:image/<subtype>;base64,...`. For Messages, require `source.type == "base64"`, `media_type` and `data`. Never search arbitrary strings, tool arguments or documents. Leave existing URLs untouched and never fetch them locally. Preserve message order, model, tool IDs, stream flags and unknown fields. If there are no candidates, forward the original bytes.

**Same protocol in and out:** Chat Completions → Chat Completions, Responses → Responses, Messages → Messages. The only allowed payload edit is replacing inline image data with URLs. Do not use `src/relay/converters`, remap models, inject prompts, translate tool calls or reconstruct response events. Reject a mismatched configured endpoint instead of converting requests.

Follow the reference's `src/relay/upstreamUrl.ts`, `forwardHeadersCommon.ts`, `upstreamTimeouts.ts` and `upstreamAbort.ts` for transport. Preserve gateway prefixes and configured query parameters. Append the matching route only once: keep a complete endpoint, avoid duplicating `/v1`, and trim trailing slashes. For example, `https://gateway.example/team/v1` plus `/v1/responses` becomes `https://gateway.example/team/v1/responses`. Preserve incoming query parameters without overriding configured keys. Never log query values. Reject base URLs with embedded credentials, fragments or a self-reference. Require HTTPS and disable redirects. Forward model authentication and version headers only to the upstream, never to storage. Remove hop-by-hop headers and recompute body length.

Relay upstream status, end-to-end headers and body unchanged, including non-2xx errors. Stream SSE bytes as received with backpressure. Cancel upstream work on disconnect. Never replay a model POST automatically, including when the model cannot fetch a URL.

## Local settings and image lifecycle

**macOS signing (R33):** Keep the release bundle ID `com.liliangshan.aiimagebridge`, signing team, designated requirement and Keychain service/account stable across upgrades. Reuse the signing identity, not a previous build’s signature. Use a separate development identity and test profile. The signing private key is a build credential, never the application encryption key. Never bypass Keychain access controls or regenerate a master key after an access denial.

Target layout under `~/.ai-ImageBridge/`: `config.json` for encrypted settings and cloud credentials, `images.json` for the encrypted image index, and `logs/` for optional sanitized diagnostics. Follow [R28–R32](REMEDIATION.md) for migration, atomic writes, locking and recovery. The OS credential store holds only the application master key. Load it once at startup or securely generate and persist it on first use. Never replace a missing key if encrypted data exists. Encrypt before writing, including temporary files; authenticate and decrypt in native memory before use. Never log keys, signed URLs, raw images or request bodies.

Legacy TOML fixture for migration tests only (not the new on-disk format):

```toml
schema_version = 1
max_body_mib = 32
max_image_mib = 10
upload_concurrency = 3
language = "auto"

[[listeners]]
name = "Primary"
port = 17890
base_url = "https://gateway.example/v1"

[[listeners]]
name = "Secondary"
port = 17891
base_url = "https://second.example/v1"

[storage]
enabled = false
name = "Default"
kind = "s3-compatible"
endpoint = "https://storage.example"
addressingStyle = "virtual-hosted"
region = "us-east-1"
bucket = "private-images"
prefix = "llsoai/images/"
credential_ref = "bridge-default"
signedUrlTtlMinutes = 60
onFailure = "inline"
```

### Storage providers

Offer four choices in the storage settings. All require a region, bucket, object prefix and credentials.

| Provider | `kind` | Credentials | Endpoint configuration |
| --- | --- | --- | --- |
| AWS S3 | `aws-s3` | Access Key ID and Secret Access Key | Derive from the AWS region. |
| Tencent Cloud COS | `tencent-cos` | SecretId and SecretKey | Derive from the region and bucket name including the APPID suffix. |
| Alibaba Cloud OSS | `aliyun-oss` | AccessKey ID and AccessKey Secret | Derive from the OSS region. |
| Custom S3-compatible | `s3-compatible` | Access Key ID and Secret Access Key | Require a custom HTTPS endpoint and offer `virtual-hosted` (default) or `path-style` addressing. |

Only show the endpoint and addressing controls for Custom S3-compatible. Never reuse a custom endpoint when switching to a native provider. Test uploads and signed downloads for each provider and both custom addressing styles. The signed URL must be reachable by the upstream model service, not just the local machine.

### Image lifecycle

Validate signed link lifetimes from 10 to 1440 minutes. Match the reference's optional automatic cleanup controls; delete only tracked objects created by this app after active links expire. Link expiry alone does not delete objects.

1. Validate the whole request before uploading. Check encoded lengths before allocating decoded buffers. Accept PNG, JPEG, GIF and WebP only when MIME and file signatures agree. Return 400 for invalid data and 413 for oversized images.
2. Compute MD5 and SHA-256 from decoded bytes. After upload and signing succeed, atomically persist the scoped MD5-to-URL association with SHA-256, object key, expiry and retention metadata. Confirm SHA-256 before reuse; refresh expired URLs in place. Scope the cache by storage endpoint, account, bucket and prefix. Use opaque object keys. Coalesce simultaneous misses for the same scoped digest and bound global upload concurrency.
3. Reuse links with at least five minutes remaining. On a stale link or restart, verify the indexed object and sign again without uploading. Re-upload missing objects. Ensure the object retention window covers the new link lifetime.
4. Apply replacements only after all URLs are ready. On storage failure, `inline` (default) forwards the original request once; `stop` returns 502 without contacting the model. Never fall back after forwarding starts.

## Delivery and acceptance

1. **Transport:** use a mock upstream to verify routing with and without `/v1`, authentication isolation, upstream errors, cancellation and delivery of the first SSE event before stream completion.
2. **Adapters:** test each protocol with mixed text, inline images, existing URLs, nested tool results and unrelated Base64 strings. Compare parsed output against fixtures and verify byte-identical no-op forwarding.
3. **Storage:** use a fake clock and mock storage. Ten concurrent requests for identical bytes should produce one upload. Test restart, expiry, missing objects, storage changes, failed uploads and both failure policies.
4. **Desktop:** verify settings persistence, port conflicts, start/stop and loopback binding. Compare the settings screen with the reference project's storage settings in a local browser and the packaged webview. Record hover, expanded errors, long endpoints and narrow layouts.
5. **Performance:** compare direct Base64, cold upload and warm cache runs with the same image history. Report forwarded bytes, storage upload bytes, cache hits and time to first event separately. Do not count a smaller upstream JSON body as equivalent to total network savings.

Once the Rust workspace exists, gate changes on `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test --workspace`. No live provider credentials are required for automated tests.
