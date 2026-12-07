# Local WacOS refresh — 2026-12-07

This checkout consolidates the personal `local-install-all` branch with the current canonical GitHub branch and the newer GitLab source history. It is a local integration branch, not a release or proof of the installed binary's version.

## Source snapshots

| Source | Ref | Commit |
| --- | --- | --- |
| Personal fork | `origin/local-install-all` | `c573e17101cf2b7ec72ba96ad7993cbf0f09337e` |
| GitLab upstream | `upstream/main` | `8ffa35d26cb430239cdb83651a9c38d972904851` |
| Canonical GitHub | `github/main` | `8b73e39882c0303e0f8c410b923d132970007551` |

Both upstream refs and the original personal branch are ancestors of `codex/wacos-refresh-2026-12-07`. The original branches and all remote PRs/MRs remain available.

## Retained and adapted concepts

| Proposals | Result in this branch |
| --- | --- |
| GitHub #29, GitLab !6/!100/!101 and the clean-build work | Preserve safe setup/update/rollback, synchronized settings, atomic TextEdit saves, Time Machine validation, restart recovery, workspace/CI handling. Include the later GitHub correction that restores the saved Winlogon shell on uninstall. |
| GitHub #30 / GitLab !1 | Preserve configurable App Nap and sibling wake-up behavior. Include retry bookkeeping for restorations that failed during shutdown/restart. No hardcoded Vivaldi exclusion is introduced. |
| GitHub #31 / GitLab !2 | Preserve the existing Flow module, official logo, live progressive preview, history and installed-app guards. |
| GitHub #32 / GitLab !3 | Preserve Normal/Medium/Large sizes and the existing design/theme selectors. |
| GitHub #33 / GitLab !4 | Preserve SimpMusic artwork, playback, library/deep-link integration and installed-app guards. |
| GitHub #34 / GitLab !5 | Preserve active T3 threads, provider identity, prompts and native WinHTTP/WebSocket replies with completion feedback. Keep the existing loopback restriction and disabled redirects/proxy rather than replace that implementation with the older curl-based PR transport. |
| GitHub #35 / GitLab !95/!96/!97/!113 | Preserve Golden Gate/tint/squircle/preview work, separate widget styling and credited Trash artwork. |
| GitHub #36 / GitLab !80 | Preserve reduced idle notification polling and native-toast suppression. |
| GitHub #37 | Preserve integrated screenshot/recording controls. Include later GitHub fixes that mux selected microphone/system audio and stop/join WASAPI workers on save, cancel and unexpected recorder exit. |
| GitHub #38 / GitLab !114 | Preserve FancyZones snap cooperation and integrate the upstream version. |
| GitHub #39 / GitLab !115 | Integrate independent idle slots, optional connected-device batteries and per-device filters. Keep idle indicators out of the way while Flow/T3 activity is using that space. Device discovery remains optional and does not promise arbitrary proprietary receiver support. |
| GitHub #40 | Adapt the shared height-limit and clipping concept to the existing locally developed panel: cap expanded height using the actual island monitor, effective DPI and work area, and clip drawing and hit targets in consistent coordinates. Preserve existing per-section paging/scrolling. |
| Other existing local features | Preserve lyrics wrapping/contrast, rounded screen corners, local capture routing, Settings toggles and relevant wallpaper-based Dock tinting. |

## Cleanup decisions

- Replace the fixed weather/battery idle rendering with the configurable slot implementation; keep the existing placement setting and defaults.
- Preserve the local panel's navigation and designs. Do not copy the draft Hub's visual layout over Flow, T3 or SimpMusic. Generic Hub cards and its public content-height override API remain outside this branch; only its common safety/layout concept is adapted here.
- Keep both Mission Control's request to hide the island and the local capture-mode handling when resolving their shared mode-selection code.
- Keep the upstream legacy Sequoia-to-WacOS restart migration path together with restart failure recovery.
- Remove the newline-only difference in `rust-teste/comum/idioma/idioma_vi.inc` after confirming its 657 logical lines are identical to GitLab upstream. No translations are removed.
- Do not delete historical remote branches, close proposals, or discard unrelated upstream features. Optional upstream snow remains off by default.

## Validation and limits

Independent review follow-up:

- Recording finalization now removes original MP4/WAV media only after a confirmed successful final save, or after explicit user discard. Audio stop, FFmpeg exit, mux, destination conflict and rename failures retain the source files. A complete staged mux is kept when only its final rename fails. The capture app writes a `.recovery.txt` report and shows the recovery paths; a retained source is not a guarantee that a prematurely interrupted MP4 is playable.
- The Timer view fits its complete minimum canvas into a short expanded viewport through the same transform used by its hit targets. This keeps Start, running controls and the sound picker inside the clipped view while preserving existing section navigation and timer wheel routing. Very short viewports produce smaller controls; their appearance has not been inspected graphically.
- App Nap writes a per-process recovery journal under the settings directory's `app-nap-recovery` folder before applying throttling. It records PID, process creation time and the original power/memory/priority state; failed snapshots or durable writes leave the app awake. Restore attempts compare creation time through the same opened process handle, so a reused PID is never changed. Completed/exited process records are removed; failures remain on disk and are loaded/retried by the next Shell startup. Shutdown logs state the remaining count and recovery folder instead of claiming every app recovered. An access-denied restore can remain pending until Windows permits access or that original process exits.
- Shell restart no longer treats an early exit with code zero or a two-second survival interval as readiness. The replacement signals a unique **preflight** event after COM/Direct2D/DirectWrite initialization. The old Shell stays usable until preflight and an independent headless recovery supervisor are both confirmed. Missing preflight, launch failure or timeout preserve the old Shell and terminate the unconfirmed replacement/supervisor. A legacy-named Shell launches its canonical sibling directly when present; ordinary Sequoia migration remains available.
- The supervisor opens pinned process handles before handoff, waits for the old PID to exit, then waits for a separate **fully-active** event. The replacement sends that event only after the mandatory windows were created and its message loop dispatched its first message. Exit or a 60-second timeout before fully-active causes the supervisor to terminate the replacement and confirm its exit before recovery; this avoids two active Shell instances.
- Recovery makes one attempt to relaunch the previous executable with migration disabled, using the same fully-active confirmation. It does not recursively start another supervisor. If relaunch fails, exits or times out, the supervisor launches Explorer to provide a usable Windows desktop. If the replacement cannot be terminated, it starts Explorer without launching another WacOS Shell. This supplies recovery after the old process has already handed off, rather than describing preflight as complete startup readiness.
- The supervisor and failure/recovery paths were inspected and parsed statically only. Live restart/migration failure cases, fallback Explorer and visual desktop recovery remain unverified.
- Recovery ownership is now coordinated with the desktop watchdog. During supervised startup, `mesa::start` creates a watchdog that acknowledges it is armed and waits without restarting WacOS or opening Explorer. After fully-active, the supervisor grants ownership and waits for an explicit acceptance acknowledgement; only then does it stop supervising that PID. Ownership events include the watched PID, so a failed replacement's watcher cannot receive the fallback process's handoff. If exit and ownership are simultaneous, an accepting watcher owns that exit; if it exits before accepting, the supervisor retains recovery responsibility. The fallback uses the same protocol. The old desktop watchdog is suspended only after preflight and the restart supervisor are confirmed; the supervisor also bounds the old process's exit wait to 60 seconds before recovery. Ordinary startup keeps its existing watchdog behavior.
- The desktop watchdog acquires and retains both its process handle and `SequoiaMesaFim-{pid}` exit-event handle before reporting armed or accepted. Failure to acquire the exit event leaves ownership with the supervisor. Immediate app exit after acceptance cannot remove the event object from under the watchdog.

- Confirmed both upstream refs and the original personal branch are ancestors of this branch.
- Checked the integration diff with `git -c core.whitespace=cr-at-eol diff --check`; CRLF-aware handling is required by inherited files.
- Parsed the changed Rust integration modules with `rustfmt --emit stdout --config skip_children=true`, discarding formatter output so files were not reformatted.
- No build, test suite, live Flow/T3/SimpMusic session, capture recording, hardware battery check or graphical inspection was run for this integration.
- No binaries were replaced and no Windows processes or user settings were changed. Runtime behavior and deployment need their own verification step.
