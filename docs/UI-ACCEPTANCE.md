# T17 UI acceptance

Status: Browser checks passed. Packaged macOS WebView failed the launch check.

| Reference / surface | Viewport and language | Action and expectation | Observed |
| --- | --- | --- | --- |
| Reference `configView.js`, `configView.css`, `cloudStorageSettings.js` | Chrome 760×650, zh-CN | Open reference components, select German, hover Refresh | Native language names, compact header and storage actions visible. Components loaded outside VS Code, not the complete extension. |
| `ui/index.html` | Chrome 760×650, zh-CN | Expand details, hover Cancel, enter duplicate port 17890 | Expanded details remained visible, Cancel highlighted, red conflict appeared below the draft. |
| Preview | Chrome 320×640, en, zh-cn, zh-tw, ko, ja, fr, de | Switch languages with a draft and a 210-character URL suffix; expect no loss or horizontal scrolling | Draft name and expanded state survived all switches. Each conflict message localized. Document width stayed 320px. |
| Storage dialog | Chrome 320×640, de | Switch to custom S3, toggle cleanup, hover Test | Single-column fields scroll above visible footer; long text wraps. |
| Translation registry | All seven locales | Check all registered keys and mounted translation references | 59 keys, seven nonempty entries each, zero unresolved mounted references. This does not assess translation quality. |
| Ad hoc signed debug bundle | macOS 760×540, system locale | Launch and press Refresh; expect visible settings | Blank content below title bar. System Events returned -1719. Native language and control behavior remain unverified. |

Release blocker: inspect the packaged asset load, startup script and language IPC before repeating the native checks. Local captures: `target/ref17.png`, `target/wide17.png`, `target/narrow17.png`, `target/native17.png`.

### R16 — Image cache

Chrome, local settings page with mocked IPC (`tests/cache.cjs`). Expanded both the cache and neighboring request history panels. Summary font, weight and color matched. At 760 px (English), inspected the disabled clear button and hovered confirmation. At 320 px (German), text and actions wrapped without overflow or clipping. Tested local clear, preview, cancel without deletion, partial failure and retry. Remote behavior was tested separately with temporary encrypted indexes and a controlled clock, not a live account.

### R17 — Native tray

The native menu follows the settings language and uses OS menu styles. Close to tray is unchecked by default. The lifecycle test exercises the close decision with an open loopback SSE response, restarts a second listener independently, reads the next event and rebinds both ports after shutdown. Chrome startup, rule editing, language switching and cache tests passed. These tests do not click an OS tray menu or hide a packaged window. Verify those actions, including Show Settings and Quit, on both packaged targets in R24.

### R18 — Launch at login

Chrome with isolated IPC (`tests/login.cjs`): compared against the adjacent storage checkbox and matched its line height. Hover, enable, disable, pending approval and cancellation passed. Inspected the English approval prompt at 760 px and German permission denial at 320 px; the label and message wrap without clipping. Rust tests use fake registration and a temporary profile lock. No real login items were modified.

Packaged verification remains outstanding: on macOS 13+ test SMAppService approval and removal; on Windows test current-user Run registration, upgrade and NSIS uninstall. Sign out and back in with registration enabled and disabled. Check that only one instance starts and that registration alone does not restore ports.

### R19 — Listener restoration

Chrome with mock IPC: compared the new checkbox with Launch at login. Hover and toggle did not change login registration. Inspected English at 760 px and German at 320 px; long labels and errors wrapped without clipping. A rejected save restored the previous check state. Rust used a temporary encrypted profile and real loopback sockets to test first launch, manual stop, replacement IDs, reordering, occupied ports, invalid targets and failed authorization. Installed-app restart remains a packaged check.

### R20 — Configuration transfer

Chrome with mocked IPC (`tests/transfer.cjs`): matched the adjacent history disclosure typography, expanded both panels, hovered confirm, switched languages, exported JSON, previewed conflicts, edited to invalidate confirmation, canceled rollback and verified refusal with active listeners. English at 760 px and German at 320 px showed wrapped actions and a bounded scrollable preview without page overflow. Rust temporary profiles covered query stripping, invalid targets, generation changes, backup failure and encrypted rollback. Cross-platform installed builds remain unverified.

### R23 — Signed updates

Local Chrome with mocked IPC (`tests/updates.cjs`): matched the transfer disclosure, hovered Check, canceled before installation, triggered stream deferral and confirmed rollback. Inspected English at 760 px and German at 320 px. Long notes and buttons wrapped without horizontal overflow. No real installation or release.

### R24 — Browser pass; packaged checks blocked

macOS 27.2.1, Chrome 158.0.8127.108, working-tree UI 0.1.0. `tests/acceptance.cjs` rendered the reference storage card with host stubs, not the entire extension. [Reference](evidence/r24/reference.png): German heading and loading state. The target uses the local history disclosure and storage card styles rather than copying the extension theme.

| Viewport | Expected and observed | Screenshots |
|---|---|---|
|760 × 650|Refresh hover highlighted; expanded history and offline update error visible. Auto selected Simplified Chinese.|[auto](evidence/r24/auto-760.png), [German](evidence/r24/de-760.png)|
|320 × 650|Controls and long German labels wrapped without horizontal page scrolling.|[auto](evidence/r24/auto-320.png), [German](evidence/r24/de-320.png)|

All seven languages and auto switched at both widths. Spanish defaulted to English. All 137 translation entries had seven nonempty strings. Browser regressions passed for delayed refresh, duplicate ports, clipboard denial and address suffixes. Five isolated metrics and transport tests passed; not native UI evidence.

The existing macOS app predates the latest UI and has an ad hoc signature without a team. No stable signing identity or isolated Windows runner was available. No installed app was launched. Clean/upgrade, two copied addresses against live listeners, switching languages during SSE and Quit socket release remain unverified in packaged builds.

### Offline device sharing and traffic overview

Chrome, 760 px and 320 px: compared the storage reference and adjacent history section, hovered confirmation, selected a synthetic recipient file and package, checked cancellation and active-listener refusal. German labels wrap, and the Chinese overview shows the transfer notice and byte totals. The browser simulated IPC; actual OS credential stores and packaged file dialogs were not exercised.

### Shared dropdowns

Chrome: compared the local settings controls with the reference cloud settings card and adjacent input fields. At 760 × 540 the language menu aligned with the header, highlighted the selected item and showed hover feedback. At 320 × 620 in German dark mode the storage list stayed inside the viewport and above the modal fields. Keyboard End/Enter changed the conversion policy; Escape closed only the menu, and Tab dismissed the history selector. Native desktop WebViews not tested.

### Add and edit rule dialogs

Chrome: compared with the storage settings dialog. The rule editor matches its width, rounded corners, field spacing and right-aligned actions. Verified add, edit, focus, dropdown selection, save, duplicate-port error, cancel, Escape and delayed refresh. German at 320 px switched to one column; long URLs remained within the input. Browser mocks only.

### Upload permission switch

Chrome with mocked IPC: compared the 36 × 20 switch with the reference settings switch and adjacent storage controls. At 760 px in Chinese, hover, click to pause and Space to resume worked. At 320 px in German, rejected activation remained off, with the retest message and label wrapping without overflow. The Rust storage test repeated pause and resume with a fresh verification object and expired original proof, then verified that credential replacement prevented reuse. No real cloud account was accessed.

### Per-rule image conversion

Chrome with mocked IPC: compared with the storage upload switch. Verified default-on creation, mouse and keyboard toggling with two active ports, and no Stop button on the running card. German labels and a long upstream URL wrapped at 320 px. The wide card retained a single action row.

### Local ZoneCode banner

Chrome, Chinese, 760 × 540 and 320 × 540: compared the reference ad-banner styling and adjacent notice. The large image fit below the header, the compact image preserved its full width without horizontal overflow, and hover showed a focus outline. The compact state started after approximately 5001 ms at both sizes. A mocked browser-open command was called only on click. The real landing page was not opened.

### Localized ZoneCode artwork

Compared six localized pairs to the original Chinese banners. Chrome at 760 px loaded both sizes in all seven locales, including Traditional Chinese for automatic zh-HK. Changing locale after five seconds kept the compact state. Also checked the German banner at 320 px. All assets are local.

### Encrypted file drop

Chrome with mock IPC, Chinese at 760 px and German at 320 px: compared with the storage and rule dialogs. Single-file drop opened a confirmation even with the transfer section collapsed. Long URLs wrapped. Cancel and Escape did not write. A wrong-device response showed a close-only error. Confirming with active listeners was refused. Rust tests separately verified wrong-device rejection, tampering and encrypted import. Native file-manager drag and drop remains untested.
