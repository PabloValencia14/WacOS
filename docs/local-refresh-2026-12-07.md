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

- Confirmed both upstream refs and the original personal branch are ancestors of this branch.
- Checked the integration diff with `git -c core.whitespace=cr-at-eol diff --check`; CRLF-aware handling is required by inherited files.
- Parsed the changed Rust integration modules with `rustfmt --emit stdout --config skip_children=true`, discarding formatter output so files were not reformatted.
- No build, test suite, live Flow/T3/SimpMusic session, capture recording, hardware battery check or graphical inspection was run for this integration.
- No binaries were replaced and no Windows processes or user settings were changed. Runtime behavior and deployment need their own verification step.
