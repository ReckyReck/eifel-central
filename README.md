<img src="ui/icon.png" width="128" alt="Eifel Mastering Central icon">

# Eifel Mastering Central

One app for all of Recky's plug-ins (Eifel Mastering): install, update and remove them with one click, on
macOS and Windows. New plug-ins and updates appear as soon as they are published – no installer per version.

Free, no accounts, no licences, no tracking. The app reads one file,
<https://reckyreck.github.io/eifel-catalog/catalog.json>, and downloads plug-ins only from
`github.com/ReckyReck/eifel-catalog/releases`, checking every download's SHA-256 checksum.

## First start

The app is free and not registered with Apple or Microsoft, so the system asks once:

**Mac (macOS 15 and newer)**
1. Open the downloaded `.dmg` and drag **Eifel Mastering Central** into **Applications**.
2. Open the app. macOS says it cannot check it – click **Done** (right-click > Open no longer works on macOS 15).
3. Open **System Settings > Privacy & Security**, scroll down to the message about Eifel Mastering Central and
   click **Open Anyway**, then enter your password.

Only needed the first time.

**Windows 10 / 11**
1. Run the downloaded `Eifel Mastering Central_…_x64-setup.exe`.
2. If SmartScreen says "Windows protected your PC": click **More info**, then **Run anyway**.
3. Central itself installs without administrator rights. Installing a plug-in asks once per install
   ("Do you want to allow this app to make changes?" – Eifel Mastering Central, unknown publisher): click **Yes**.

## Versions

Current: **0.6.1** (alpha). Alpha numbers 0.MINOR.PATCH: PATCH = fixes only, MINOR = new features or look.
Version lives in three files and must match: `src-tauri/tauri.conf.json`, `src-tauri/Cargo.toml`, `package.json`
(plus the fallback in `src/main.ts`).

| Version | Date | What changed |
| --- | --- | --- |
| 0.1.0 | 24 Nov 2026 | Catalog window: rack units, filters, search, settings (step 5) |
| 0.2.0 | 25 Nov 2026 | INSTALL works on the Mac (step 6); test releases for testers |
| 0.3.0 | 27 Nov 2026 | INSTALL works on Windows (VST3, one UAC prompt, step 8); test release carries the Windows Setup too |
| 0.4.0 | 28 Nov 2026 | Step 7: UPDATE (with what's new), UPDATE ALL (one password prompt), OPTIONS ▾ (what's new, reinstall, remove), UNINSTALL ALL, DAW check. SEND FEEDBACK ▾ in the header and "Report a bug" / "Request a feature" in every plug-in's OPTIONS |
| 0.5.0 | 30 Nov 2026 | Feedback form INSIDE Central: connect once with GitHub (device code), reports sent directly under the tester's name (label "source: tester"), screenshots, required fields checked, draft kept until sending worked. Browser link stays as fallback. Testers' requests: INSTALL ALL (#2), Central checks for a newer Central at start (#3), splash screen while the catalog and pictures load (#4), app logo in the header (#5) |
| 0.5.1 | 1 Dec 2026 | Fix (tester report): the feedback form could not be scrolled to the end and the system info box was squeezed to one line. Parts of a dialog no longer shrink; the form's middle scrolls, title and Send / Close stay visible |
| 0.5.2 | 1 Dec 2026 | Fix (feedback #13): "Check at start" is ON after installing, also where an older Central had saved it off (the key did nothing before 0.5.0, so that old "off" is reset once). Switching it on looks for a newer Central right away |
| 0.6.0 | 2 Dec 2026 | Central updates ITSELF (feedback #14): the amber bar says "Install now", Central downloads the signed update, checks it, replaces itself and starts again (Windows: the Setup runs by itself). Older releases without update files: "Download" as before. Pictures dropped anywhere on the feedback form go to its screenshots (a picture dropped on a text field used to type its file path in) |
| 0.6.1 | 3 Dec 2026 | Fix (feedback #15): the footer said "Open: Logic Pro" although Logic was quit - helpers, services and login items inside Logic Pro.app that keep running counted as "Logic is open". Now only an app's own main program counts. First release that 0.6.0 can install by itself ("Install now") |

## Status

| Step | What | State |
| --- | --- | --- |
| 5 | App window: catalog, filters, search, settings (design from the plug-ins) | done (0.1.0) |
| 6 | Install on the Mac: download, SHA-256, password prompt, `installed.json` | done (0.2.0) |
| 7 | Update, remove, DAW check, "uninstall all" (Mac and Windows) + "Send feedback" | done (0.4.0, tested 28 Nov) |
| 8 | Windows: install VST3 with one UAC prompt, recognise installed copies | 0.3.0 – in test |
| 9 | Self-update (signed updates) | |

## What INSTALL does (Mac, 0.2.0)

1. Downloads the plug-in's ZIP – only from `https://github.com/ReckyReck/eifel-catalog/releases/download/`, over HTTPS.
   The LED chain shows the progress; CANCEL stops it (nothing changed).
2. Checks the SHA-256 against the catalog. A mismatch stops everything with a clear message.
3. Unpacks into a private temporary folder (paths with `..` or absolute paths are refused) and checks that the
   expected bundles are inside and carry the plug-in's bundle id.
4. Copies the formats switched on in Settings (AU, VST3) into the chosen place:
   **System** = `/Library/Audio/Plug-Ins` – macOS asks for the administrator password **once** for the whole copy;
   **Only my user** = `~/Library/Audio/Plug-Ins` – no password.
   An older copy is moved aside first and put back if anything fails; it is deleted once the new one is in place.
5. Notes the install in `~/Library/Application Support/com.mystudio.central/installed.json`
   (id, version, formats, location, paths, date).
6. Restarts macOS's Audio Unit list service (`AudioComponentRegistrar`, it starts again by itself), so the DAW
   sees the new Audio Unit at its next start.

Safeguard: a plug-in found in the plug-in folders that Central did not install (or that changed since) shows
**INSTALLED (NOT BY CENTRAL)**; its button is **REPLACE…** and asks first. Central removes no quarantine flags.

Checks: `cd src-tauri && cargo test` (offline tests: request checks, safe unpacking, copy with rollback, the whole
install into a scratch folder, recognising installed copies; the Windows way – moduleinfo.json, copy with rollback,
the administrator helper's plan check – runs on every computer). "Build app" also runs the ignored test on GitHub's Mac:
it downloads every Mac plug-in of the live catalog, checks its SHA-256, unpacks it and verifies the code signature.

## What INSTALL does (Windows, 0.3.0)

Same checks as on the Mac (address, size, SHA-256, safe unpacking). Then:
1. The download must contain `<Name>.vst3` (a folder with `Contents/x86_64-win/<Name>.vst3` and
   `Contents/Resources/moduleinfo.json`). Windows VST3 bundles have no Info.plist: Central reads the **version**
   from moduleinfo.json and checks that the plug-in's class id carries Recky's maker code **Mstd**.
2. Copies it into `C:\Program Files\Common Files\VST3` – the folder every Windows DAW (Cubase/Nuendo included)
   scans. For that Central starts itself once more "as administrator" (`--copy-plugins <plan.json>`): **one** UAC
   prompt per install. That helper copies only bundles named in the plan, only into that VST3 folder.
   An older copy is renamed to `<Name>.vst3.central-old` first and renamed back if anything fails. If the old copy
   cannot be moved (a DAW has it open), Central says so: close the DAW and try again.
3. Notes the install in `%APPDATA%\com.mystudio.central\installed.json`.
4. No "Only my user" choice on Windows: the per-user VST3 folder (`%LOCALAPPDATA%\Programs\Common\VST3`) is in
   Steinberg's VST3 rules, but not every DAW scans it and Cubase cannot add VST3 folders. Central still recognises
   copies found there.
5. Unsigned app: SmartScreen asks once at the first start (More info > Run anyway); a code-signing certificate
   would remove that (costs money, not planned).

Checks on Windows: "Build app" runs `cargo test -- --include-ignored` on GitHub's Windows computer too: offline
tests, a real "Run as administrator" round trip, and download + SHA-256 + unpack of every Windows plug-in of the live
catalog (version and maker code checked, nothing installed).

## Update, remove, DAW check (step 7, 0.4.0)

* **UPDATE** opens a dialog with the new version's notes (catalog changelog), then installs it **where the old copy
  is, with the formats it has** (so no old copy is left behind). If anything fails, the old copy is put back.
* **UPDATE ALL** (header): one dialog for every plug-in with an update. Central downloads and checks them one after
  the other, then copies all of them with **one** password prompt (Mac) / **one** UAC prompt (Windows). A plug-in
  whose download fails is left out and shown with a red LED chain (hover for the reason); the others still go
  ahead. CANCEL or a cancelled prompt changes nothing.
* **OPTIONS ▾** on every plug-in: *What's new in x.y.z*, *Reinstall* (same version again, same place), *Remove…*,
  *Report a bug*, *Request a feature*. For plug-ins that are not installed or need an update, OPTIONS is the small
  key under the main button.
* **Remove…** lists the exact files first. It deletes every copy of the plug-in in both plug-in folders (also copies
  Central did not install - the dialog says so) and nothing else: Central finds them with the same check as for
  "installed" (Mac: bundle id; Windows: maker code Mstd). All-or-nothing: the bundles are moved aside first and put
  back if one cannot be moved. Mac: one password prompt for the system folder. Windows: the same administrator
  helper as INSTALL (`--copy-plugins <plan.json>`, now also with a "remove" list, only bundles directly in
  `Common Files\VST3`). `installed.json` forgets the plug-in.
* **Settings > Uninstall all**: the same for every installed plug-in, one prompt for all.
* **DAW check**: the footer shows "No DAW open" or "Open: Logic Pro" (checked every 5 seconds: Mac `ps`, Windows
  `tasklist`; on the Mac only an app's main program `<Name>.app/Contents/MacOS/<program>` counts, not helpers inside it (0.6.1); Logic, MainStage, GarageBand, Live, Cubase, Nuendo, WaveLab, Studio One, REAPER, Bitwig, Pro Tools,
  FL Studio, Reason, DP, LUNA, Waveform, Ardour, Mixbus, Audition). The Update / Replace / Remove dialogs warn when a
  DAW is open. It is a warning, not a lock: on Windows a plug-in the DAW has loaded cannot be replaced (Central then
  says "is your DAW open?" and keeps the old copy).

## Self-update (0.6.0, eifel-feedback #14)

* Tauri's updater (`tauri-plugin-updater`, used from Rust only - the window has no updater permission). At start
  (Settings > "Check at start") `central_update` asks
  `https://github.com/ReckyReck/eifel-central/releases/download/central-update/latest.json`. If it names a newer
  version: amber bar "... Central installs it itself and starts again" + **Install now** (`central_install_update`:
  download with progress, signature check, replace, restart). If the updater cannot answer (no latest.json, offline):
  the release list as in 0.5.x, **Download** only. A failed install falls back to Download and says why (Mac: keep
  Central in Applications - it cannot replace itself from the disk image).
* **Signature**: every update file is signed on GitHub with Recky's key; each Central checks it with the public key in
  `tauri.conf.json > plugins.updater.pubkey` before installing. Nobody without the secret key can push an update.
  - Secret key: `~/.tauri/eifel-central.key` on Recky's Mac (made 2 Dec with `npx @tauri-apps/cli@2 signer
    generate`, portable Node in `~/.tauri-tools`), password in Recky's password manager. Both are also the repo
    secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (Settings > Secrets and variables >
    Actions). **Never lose or change them**: a Central signed with another key can not update the testers' copies
    (they would have to install by hand once).
  - "Build app" stops at once with a clear message if the secrets are missing.
* **What a test release now carries**: the .dmg and the Setup.exe as before, plus `..._universal.app.tar.gz` (the Mac
  update, both chips) and the two `.sig` files. The release job writes `latest.json` (version, date, URL + signature
  for `darwin-aarch64`, `darwin-x86_64`, `windows-x86_64`) into the fixed pre-release **`central-update`** (created
  by the first 0.6.0 run; do not delete it) - "latest" on GitHub would skip test releases, so a fixed place is used.
* Windows: `installMode: passive` - the Setup shows a small progress window, needs no clicks and no UAC (Central is
  installed for the user) and starts Central again. Mac: the .app is replaced where it is, then Central restarts.
  macOS may ask for the keychain password once after an update (Central is not Developer-ID signed) for the GitHub
  feedback connection: "Always Allow".
* The first self-update can only start FROM 0.6.0: testers install 0.6.0 by hand (0.5.x shows "Download").

## Testers' requests in 0.5.0 (eifel-feedback #2 - #5)

* **#2 INSTALL ALL** (header, left of UPDATE ALL): one dialog with every plug-in that is not on this computer yet,
  then the same one-job install as UPDATE ALL (formats and place from Settings, ONE password / UAC prompt).
  Plug-ins found but not installed by Central are not touched (they keep REPLACE...).
* **#3 Newer Central**: with Settings > "Check at start" on, Central asks GitHub for the releases of this repo
  (`src-tauri/src/selfupdate.rs`, public API, no token) and shows an amber banner "A newer Eifel Mastering Central is
  ready: x.y.z" with *Download* (opens the release page - only `.../releases/tag/central-vX.Y.Z` is allowed) and
  *Later* (until the next start). Settings shows "x.y.z is ready - download" next to the version. Central does not
  install itself (that is step 9).
* **#4 Splash screen**: logo, name, version and an amber loading bar (catalog -> installed plug-ins -> pictures
  n / total). The markup is in `ui/index.html`, so it shows at once; `src/splash.ts` loads every faceplate picture
  before the list appears (gives up after 8 s; shown at least 0.7 s). The pictures are no longer "lazy".
* **#5 Logo** (`ui/icon.png`, the app icon) left of "Eifel Mastering Central" in the header.

## Feedback form inside Central (0.5.0)

* SEND FEEDBACK ▾ (header) and OPTIONS ▾ > Report a bug / Request a feature now open a form **inside Central**:
  Bug · Feature request · Idea, the same fields and choices as the GitHub forms, pre-filled (plug-in, installed
  version, system, title prefix `[Bug] Recky's Rider 0.1.0: `). Required fields (title, description, version for
  bugs) are checked before sending. Up to 3 PNG / JPG pictures (5 MB each): drop, paste or choose. "Add system info"
  (on) adds Central, the system and every installed plug-in with its version.
* **Connect once** (in the form or Settings > Feedback): GitHub App "Eifel Feedback" (Client ID
  `Iv23lib27UJpq7TwPU3H`, installed only on `ReckyReck/eifel-feedback`, Issues + Contents read/write) with the
  device flow - Central shows a code in the amber display, *Copy code & open GitHub*, the tester confirms it.
  Central keeps NO client secret, private key or fixed token. The tester's token (8 h) and refresh token (6 months)
  live in the system keychain (`keyring` crate: macOS Keychain / Windows Credential Manager) and are renewed with
  client_id + refresh_token. Mac: Central is not Developer-ID signed, so after a Central update macOS may ask for the
  keychain password ("Always Allow"); declined = not connected, connect again. *Disconnect* removes it.
* **Sending** (Rust, `src-tauri/src/github.rs`): pictures first into the repo (`attachments/<yyyy-mm>/<id>-<name>`,
  linked as `https://github.com/ReckyReck/eifel-feedback/blob/main/...?raw=true`), then the issue under the
  tester's name with labels `type: …`, `status: new`, `plugin: <id>` / `app: central` / `plugin: new`,
  `source: tester`. `build_issue_body` is the one place that writes the text, with the live form headings
  (`### Plug-in / App` …), so auto-label.yml works as for reports made on github.com. Sending is a
  `FeedbackSender`; a relay for users without GitHub (Stage 3, only on Recky's order) can be added next to
  `GitHubDirectSender`. Its name / e-mail fields are built but hidden (`SHOW_RELAY_FIELDS`).
* **Nothing gets lost**: the form is kept as a draft (`feedback-draft.json` in Central's app-data folder, never the
  token) while typing, on Close and when sending fails; it comes back the next time the form opens, and is deleted
  only after sending worked. Errors: offline (draft kept), connection ran out (connect again, draft kept), not
  invited ("ask Recky for an invitation").
* Not connected: no browser link (the private repo is a 404 for outsiders). Connected: *Open in browser instead*
  (the 0.4.0 link, now with `source: tester`).
* Not yet: the plug-ins' own "?" entry (deep link) - Recky to decide where it goes.

## Send feedback in the browser (0.4.0, now the fallback)

* Header key **SEND FEEDBACK ▾**: *Report a bug*, *Feature request*, *Idea* - about Central itself.
  Every plug-in's **OPTIONS ▾**: *Report a bug*, *Request a feature* - about that plug-in.
* Central only opens a web address in the default browser: a new issue form in the private repo
  `ReckyReck/eifel-feedback` (GitHub Issue forms, spec in the project note plan-Central-feedback.md). No token, no
  server, no GitHub API. Filled in: title (`[Bug] Recky's Rider 0.1.0: `), labels (`type: bug,status: new,plugin:
  reckys-rider`, or `app: central`), version, and for bugs the system (`macOS 26.1 (Apple Silicon)` /
  `Windows 11 26100.2314 (x64)` / `(ARM)`). Dropdowns cannot be pre-selected by GitHub; the tester picks them.
* Security: the window has no permission to open web pages. The Rust command `open_feedback` opens only addresses
  starting with `https://github.com/ReckyReck/eifel-feedback/issues/new` (URL-encoded, at most 6000 characters).
* The repo is private (invited testers only). **Before any public release, hide or change these links.**

## Test release for testers

github.com > eifel-central > Actions > "Build app" > Run workflow, tick **Publish a test release**. When it is green,
the app is at <https://github.com/ReckyReck/eifel-central/releases> (pre-release `central-v0.6.1`, with the Mac
`.dmg` and the Windows `_x64-setup.exe`); testers need no GitHub account. A version can only be published once – raise it for the next test build.

## Project layout

| Path | What it is |
| --- | --- |
| `src/` | The window's code (TypeScript, no framework): `catalog.ts` (load + check catalog.json), `state.ts` (settings, "new", installed), `install.ts` (install / update all / remove, follows the progress), `feedback.ts` (browser feedback addresses), `feedbackForm.ts` (the feedback form), `github.ts` (connect / send calls), `splash.ts` (splash screen), `computer.ts` (DAW check, system), `view.ts` (rack units, menus, dialogs), `i18n/en.ts` (all texts) |
| `ui/` | What the window loads: `index.html`, `css/central.css` (colour tokens from the plug-ins), `fonts/` (Inter, OFL licence), `js/` (built from `src/`) |
| `src-tauri/` | The app shell (Tauri 2, Rust): `src/main.rs` (commands for the window), `src/installer.rs` (download, checksum, unpack, copy, remove, installed.json + tests), `src/system.rs` (DAW check, system text, allowed web addresses + tests), `src/selfupdate.rs` (newer Central? + tests), `src/github.rs` (feedback: device flow, keychain, sending, issue text + tests), `tauri.conf.json` (window, security rules, bundles), `icons/` |
| `.github/workflows/build-app.yml` | Builds the Mac `.dmg` and the Windows installer on GitHub |

Build: github.com > eifel-central > Actions > "Build app" > Run workflow. Texts: all in `src/i18n/en.ts`
(English); another language = a copy of that file.
