# AI Image Bridge implementation plan

Use one checkbox per task. All tasks start pending. Start a task only when its dependencies are complete. Tasks with satisfied dependencies can run in parallel. [Development guide](DEVELOPMENT.md) defines the product contract.

## Execution rules

- Copy the task ID, title, dependencies and acceptance criteria into each work item. Attach test results before checking it off. A blocked task stays unchecked; record the blocker and next action.
- Reference `claude-code-config-helper-new` under the sibling `tools/` directory. Compare `media/cloudStorageSettings.js`, `src/cloudStorage/` and `src/relay/` before implementing their equivalents. Do not depend on the extension at runtime.
- Non-negotiable: desktop UI, loopback only, no protocol conversion, no automatic model retries. Only recognized inline image fields may change. Use synthetic fixtures and local mocks by default.

## 1. Foundation

- [x] **T01 — Bootstrap the desktop workspace** · Depends on: none
  - **Verified:** macOS Launch Services opened the debug app without a TTY. No TCP listener was present; the desktop showed the idle state. `cargo test --offline --workspace` passed (1 test). Compared the Chrome preview with the reference `cloudStorageSettings.js` card and `configView.css`: heading size and card spacing follow the reference; refresh, hover and expansion worked. A 180-character string wrapped at 320px without horizontal overflow.
  - Create a Rust workspace, Tauri shell, bundled settings UI and browser preview with mocked native commands. Define interfaces for listeners, image replacements, storage and the clock.
  - **Accept:** the app opens without a terminal or an active listener. The browser preview loads without native APIs. A workspace smoke test passes.
- [x] **T02 — Persist settings and protect credentials** · Depends on: T01
  - **Verified:** offline workspace tests (3 passed) and strict Clippy passed. Temporary-home tests restored both ports and Japanese, verified Unix permissions, rotated fake credentials and preserved malformed and future-version files. The macOS Keychain adapter compiled; tests did not access real credentials.
  - Implement the versioned TOML schema in `~/.ai-ImageBridge/`, atomic saves, OS keychain references, restricted permissions and redacted errors. Provide a temporary home and fake keychain for tests.
  - **Accept:** two listeners and a language override survive restart. A malformed file is reported without overwriting it. No plaintext credentials appear in settings, logs or UI responses.
- [x] **T03 — Build reproducible integration fixtures** · Depends on: T01
  - **Verified:** 7 offline workspace tests passed, including 4 integration tests. Two loopback upstreams each captured three exact request bodies. Tests verified gated SSE completion, a single call on timeout, and link expiry and renewal after one simulated upload. Strict Clippy passed.
  - Provide two independent mock upstreams, a fake storage service, a controllable clock and JSON fixtures for all three protocols.
  - **Accept:** tests can count uploads and upstream calls, delay SSE completion, capture forwarded bytes, expire links and simulate timeouts without live credentials.

## 2. Transport and image handling

- [x] **T04 — Manage independent listeners** · Depends on: T02, T03
  - **Verified:** 8 offline tests and strict Clippy passed. The listener test routed 17890 and 17891 to distinct mocks, rejected invalid ports and self-routes, preserved the original route on failed edits, switched a live target, and rebound both ports after shutdown.
  - Bind one `127.0.0.1` listener per saved rule. Validate ports and upstream URLs, reject self-routing and isolate start, edit, stop, remove and shutdown operations.
  - **Accept:** ports 17890 and 17891 route to different mocks. Duplicate, out-of-range and occupied ports produce per-rule errors. A failed edit leaves the existing listener working. No wildcard or LAN binding exists.
- [x] **T05 — Forward requests and stream responses** · Depends on: T04
  - **Verified:** 11 offline workspace tests and strict Clippy passed. Both ports replayed all three fixtures byte-for-byte with isolated credentials. Tests covered path and query joining, header filtering, 400/404/405/413/415, raw 429 responses, no redirect on 307, first SSE event delivery and upstream cancellation on disconnect.
  - Implement the three POST routes, base path and query joining, header filtering, body limits, cancellation and backpressure. Do not follow redirects or translate errors.
  - **Accept:** replay each fixture through both ports. No duplicated `/v1` or endpoint suffix. Authentication reaches only the selected upstream. Verify 400/404/405/413/415, upstream errors, first SSE event before completion and cancellation on disconnect.
- [x] **T06 — Locate and replace inline images** · Depends on: T03
  - **Verified:** 13 offline workspace tests and strict Clippy passed. Fixture comparisons covered all three protocols, function outputs, nested tool results, SHA-256 grouping and byte-identical no-op forwarding. Invalid Base64, mismatched signatures, unsupported MIME types and oversized images caused zero mock uploads.
  - Implement separate field walkers for Chat Completions, Responses and Messages using the development guide's field table. Include function outputs and nested tool results. Validate size, MIME and signatures before upload. Group decoded bytes by SHA-256.
  - **Accept:** fixture comparisons show only expected image changes. Preserve ordering, detail, unknown fields and tool IDs. URLs, file IDs, documents and arbitrary Base64 text remain untouched. Reject malformed or oversized images before storage calls.

## 3. Storage and integration

- [x] **T07 — Implement storage profiles and verification** · Depends on: T02, T03
  - **Verified:** 16 offline tests passed, including three storage-flow tests. Mock probes covered provider fields, TTL boundaries, cancellation, failed verification, expiry, credential rotation and explicit save and consent. The adapter receives only a storage profile and storage credentials, not model headers. Strict Clippy passed. No live cloud credentials were used.
  - Define upload, verify, sign and delete operations. Validate provider-specific fields and link lifetime (10–1440 minutes). Implement cancellable synthetic probes, explicit save and upload consent.
  - **Accept:** failed, cancelled or stale tests cannot enable uploads. Editing credentials invalidates verification. Model headers never reach storage.
- [x] **T08 — Implement AWS S3 and custom S3** · Depends on: T07
  - **Verified:** 17 offline tests and strict Clippy passed. Loopback mocks checked PUT, signed GET, byte comparison and DELETE for regional AWS, custom virtual-hosted and custom path-style endpoints. Switching to AWS cleared custom addressing and disabled uploads. Mocks checked signature format, not cryptographic validity. No live storage was contacted.
  - **Accept:** test upload, signed GET and cleanup against mocks for native S3 and both custom addressing styles. Switching to AWS clears the custom endpoint.
- [x] **T09 — Implement Tencent COS** · Depends on: T07
  - **Verified:** 19 offline tests and strict Clippy passed. COS tests checked APPID validation, regional host, a fixed signature computed independently with Python, and loopback PUT, signed GET, byte comparison and DELETE. No live COS account was used.
  - **Accept:** verify APPID-suffixed bucket validation, regional addressing, signing, upload, signed GET and cleanup against COS fixtures.
- [x] **T10 — Implement Alibaba Cloud OSS** · Depends on: T07
  - **Verified:** 21 offline tests and strict Clippy passed. PUT, GET and DELETE signatures matched fixed ali-oss SDK vectors. Tests covered invalid buckets, public regional endpoints, upload, signed read with byte comparison, and cleanup using a loopback mock. No live OSS account was used.
  - **Accept:** verify bucket validation, regional addressing, signing, upload, signed GET and cleanup against OSS fixtures.
- [x] **T11 — Share the image cache safely** · Depends on: T06, T07
  - **Verified:** 23 offline tests, formatting and strict Clippy passed. Two loopback ports shared one upload across ten concurrent requests; distinct uploads peaked at the configured limit of two. SQLite restart, account isolation, renewal, missing-object recovery and protection of active links and unrelated objects passed with mock storage.
  - Add a scoped SQLite index, bounded uploads, concurrent deduplication, in-memory signed links and optional cleanup.
  - **Accept:** ten concurrent requests across two ports with identical bytes and storage scope cause one upload. A different account misses the cache. Restart reuses existing objects, expired links refresh, missing objects re-upload and cleanup never deletes unrelated objects or objects with active links.
- [x] **T12 — Connect image processing to forwarding** · Depends on: T05, T08, T09, T10, T11
  - **Verified:** 26 offline tests passed, plus formatting and strict Clippy. All three protocols used one upload across cold and warm requests. Disabled and image-free requests remained byte-identical. A second upload failure forwarded the original once under `inline` or returned 502 with no upstream call under `stop`. Upstream 503 responses were never replayed.
  - **Accept:** for every protocol, verify cold upload and warm reuse. Disabled uploads and no-image requests preserve original bytes. Force one image in a batch to fail: `inline` sends the original body once; `stop` returns 502 with zero upstream calls. Never send partial replacements or replay an upstream error.

## 4. Desktop settings

- [x] **T13 — Implement language selection** · Depends on: T02
  - **Verified:** Chrome at 320px resolved all seven locales, Hong Kong Chinese and Spanish → English fallback. French survived reload; switching back to automatic preserved an injected draft input and restored Simplified Chinese. Compared hover and selection with the reference `configView.js` language row and `configView.css`: the 150px selector wraps with its label and expanded German text fits without horizontal scrolling. All 26 Rust tests and strict Clippy passed.
  - **Accept:** resolve the system locale before first paint. Test `en`, `zh-cn`, `zh-tw`, `ja`, `ko`, `fr`, `de` and unsupported-locale fallback. Manual changes persist across restarts. Follow system restores automatic selection without losing unsaved edits.
- [x] **T14 — Build the listener manager** · Depends on: T04, T13
  - **Verified:** Chrome preview at 760px, compared with the reference `configView.css` provider card. Tested hover, creation, independent start/stop, editing, deletion and row-local errors. After moving 17891 to 17892, clipboard reads confirmed `/v1` for Chat/Responses and the root for Messages. German at 320px wrapped a 200-character URL without horizontal overflow. All 26 Rust tests and strict Clippy passed. Packaged UI integration is scheduled for T16.
  - **Accept:** create, edit, start, stop and delete independent rules. Show all saved local addresses together. Verify clipboard contents after port changes: `http://127.0.0.1:<port>/v1` for Chat/Responses and `http://127.0.0.1:<port>` for Messages. Show copy failures and port conflicts on the correct row.
- [x] **T15 — Build storage settings** · Depends on: T07, T13
  - **Verified:** Compared the Chrome preview with the reference `cloudStorageSettings.js` modal and `configView.css` at 760px. Tested all four provider forms, masked credentials, conditional fields, failure policy, retention, timeout, cancellation, retest after edits, save and explicit enable using simulated storage. At 320px in German, a long endpoint initially overlapped the footer. A separate scroll container fixed the overlap; controls remained visible on retest. All 26 Rust tests passed. Live desktop commands are scheduled for T16.
  - **Accept:** match the reference's conditional fields, secret masking, test → save → enable flow, failure policies and cleanup controls. Verify all four provider forms with mocked native commands, including timeout, cancellation and retest states.
- [ ] **T16 — Connect the live desktop controls** · Depends on: T12, T14, T15
  - **Accept:** exercise both listeners through copied URLs in the packaged app. Show correct upload counts, cache hits, request sizes and sanitized errors. Switching language must not interrupt a stream. Quit releases both ports.

## 5. Release checks

- [ ] **T17 — Verify UI and localization** · Depends on: T16
  - **Accept:** open the reference settings and target preview in a local browser, then check the packaged webview. Record reference, viewport, language, action, expected and actual results. Exercise hover, expand, switching, long addresses, narrow layouts and errors. Check translation keys across all seven locales. A build alone does not pass.
- [ ] **T18 — Verify the release candidate** · Depends on: T17
  - **Accept:** run `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`, UI tests and a packaged launch with a clean profile. Compare direct, cold and warm requests using identical fixtures; report body bytes, storage bytes and time to first event separately. Document installation, configuration and rollback. Label untested live backends explicitly; use real storage only with authorization.

## Suggested scheduling

Start with T01. Then run T02 and T03 together. Once both finish, T04, T06, T07 and T13 can proceed independently. T08–T10 can run in parallel after T07. Use T12 as the backend integration gate and T16 as the desktop integration gate. The dependencies on each checkbox are authoritative.
