# Release acceptance gate

No release/closure until evidence exists for all P0 items. Draft PRs are not completion.

| Gate | Evidence required | State |
|---|---|---|
| Full build | npm install with lockfile; npm test; npm run build on CI | Windows/Linux npm ci, 53 unit tests and build passed on 0ae967e, [run 49025313998](https://github.com/demoanddemo/aboboo-next/actions/runs/49025313998) |
| Media | Real WAV/MP3/MP4 import, playback, rate, A-B timing and cancellation; record actual loop error | Chrome Windows/Linux 8/8 on 50a1cdc; acoustic output and WebView2 pending |
| Waveform | Zoom, pan, drag, undo/redo, large-file memory and performance | Pending |
| Subtitle | SRT/VTT/LRC/JSON fixtures, timing, split/merge, sentence navigation | Pending |
| Dictation | Hidden reference, full/cloze, word diff, history and clear | Full sentence, cloze persistence/clear and unordered cloze browser flows passed on affeb99; full article, word timing and saved progress pending |
| Shadowing | Mic permission, recording, local storage/export, dual-track playback, pitch/rhythm | Pending |
| AI | Real local ASR/VAD on supported machine, editable segments, no unexpected upload | Pending |
| Course | Save/reopen/export/import projects without data loss | Pending |
| Desktop | Windows installer, offline first-run, permissions, regression | Pending |
| Feature parity | Test original program and reconcile differences, licenses and scope | Pending |

Keep evidence in PRs and this checklist; never infer tests passed from code presence. Scope: independent implementation, no proprietary resource copying. The initial browser prototype is not a Windows release.

Browser integration tests added for generated PCM WAV, playback rate, finite repeat, SRT import and dictation. Both Chromium tests passed on 0ae967e (5.1s total); no MP3/MP4 or precise loop error evidence yet.

2026-12-12: [run 49019298349](https://github.com/demoanddemo/aboboo-next/actions/runs/49019298349), commit 9d7b2e9: Linux unit tests and build passed; Chromium installation failed because Playwright 1.51.1 does not support Ubuntu 26.04; Windows cancelled by matrix fail-fast. Browser tests did not run. Recovered the generated lockfile verbatim from CI logs (validated JSON, direct dependency specs and registry integrity fields); pinned Ubuntu 24.04, disabled matrix fail-fast and switched to npm ci. New run required to validate lockfile and browser installation. License metadata inventory is preliminary, not a full license/security audit.

2026-12-12: verified successful run 49025313998 on locked dependencies. Added browser regression cases for waveform drag/undo/redo and repeat-gap cancellation; new cases pending CI. Windows browser tests not yet run.

2026-12-12: verified [run 49031839313](https://github.com/demoanddemo/aboboo-next/actions/runs/49031839313) on d5fdfa2: Windows/Linux 53 unit tests and build passed; Linux Chromium 4/4 passed (10.8s), including waveform drag/undo/redo and repeat-gap cancellation. Added Windows Chromium execution and an interior A-B boundary regression with sampled media-clock evidence (150 ms overshoot tolerance); new checks pending. Sampling is not acoustic output measurement. MP3/MP4 remain pending.

2026-12-12: [run 49037263302](https://github.com/demoanddemo/aboboo-next/actions/runs/49037263302), a665923: both Windows and Linux Chromium passed 4/5; the new interior-boundary test failed before playback at exact drag-label assertion. No overshoot measurement was obtained. Suspected CSS-pixel rounding; revised test checks drag within 20 ms then sets exact 1–2 s via SRT to isolate playback precision. The 150 ms overshoot threshold remains unchanged. New CI required; no merge.

2026-12-12: [run 49043136223](https://github.com/demoanddemo/aboboo-next/actions/runs/49043136223), 8930585: both browsers 4/5; drag assertion reported 1.00 s start error, not pixel rounding. The canvas may be below viewport without prior zoom button interaction. Split into independent tests: exact SRT-based repeat timing and direct interior drag with explicit scroll into view, fresh bounding box and polled assertion. Retain 20 ms drag and 150 ms overshoot thresholds. Cause not yet confirmed; no measured repeat error. New CI pending.

2026-12-13 UTC: verified [run 49048589095](https://github.com/demoanddemo/aboboo-next/actions/runs/49048589095), commit 6e984c5: both platforms 53 unit tests, production build and 6/6 Chromium tests passed (Linux 14.5s, Windows 18.3s). Interior drag passed 20 ms threshold; sampled A-B end=2 and max=2 on both platforms. This is sampled media-clock evidence only, not acoustic precision. Added generated MP3 and H.264/AAC MP4 browser playback regression using FFmpeg as CI-only fixture generator; new test and FFmpeg installation pending. No FFmpeg bundled in application; codec support and fixture generator licensing need review before distribution. No PR merge yet.

2026-12-13 UTC: [run 49053878945](https://github.com/demoanddemo/aboboo-next/actions/runs/49053878945), 3e79d6b: both platforms npm ci, unit tests, build, FFmpeg install passed; browser 6/7 (Linux 24.3s, Windows 26.5s). Combined MP3/MP4 test failed at duration predicate; log does not identify format. Suspect bundled Chromium codec availability; switch to branded Chrome for media compatibility, split formats into independent tests, log canPlayType and media error/state, use explicit H.264 baseline profile. No assertion removed or skipped. New CI required; no merge. Chrome is a test environment, not bundled application dependency; Windows WebView2 still requires independent validation.

2026-12-13 UTC: verified [run 49059124137](https://github.com/demoanddemo/aboboo-next/actions/runs/49059124137) on 50a1cdc: both jobs succeeded, 53/53 unit tests and production build per platform, Chrome 8/8 (Windows 35.2s, Linux 24.4s). MP3 duration Windows 4.033063 s, Linux 4 s; MP4 duration 4 s, width 160 both; all media errors null, both codecs reported probably. Sampled A-B end/max 2 s both. This validates the branded Chrome test environment, not the cause of the earlier combined failure in isolation. WebView2 and acoustic output remain unverified.

2026-12-13: develop bcf4611 passed Windows/Linux npm ci, unit tests and build ([49112532865](https://github.com/demoanddemo/aboboo-next/actions/runs/49112532865)); acceptance candidate b8a79ce passed both platforms including browser integration ([49064305369](https://github.com/demoanddemo/aboboo-next/actions/runs/49064305369)). Integrate develop while retaining the candidate lockfile (includes Playwright); add cloze persistence/clear browser regression. New merged candidate checks pending.

2026-12-18: PR #17 head affeb99c98a28065d31f82a80157d2b68b189e11 passed [Build and test](https://github.com/demoanddemo/aboboo-next/actions/runs/50406146658) and [Repeat engine verification](https://github.com/demoanddemo/aboboo-next/actions/runs/50406146670). Windows/Linux each passed npm ci, 59 unit tests, production build and 10/10 Chrome tests (32.5s/27.5s respectively), including unordered duplicate matching, invalid input, reset and cloze persistence/clear. Merged as a906d2dbea2af25d45eba5d7ef5f62656a631cf6; post-merge CI pending. Issue #6 remains open: article dictation, word-level audio, progressive hints and resumable progress are not accepted. No original-program or desktop acoustic verification claimed.

2026-12-19 UTC: verified post-merge develop commit c4ea6349b98e14a956ed9fbf8647b20a9a0e8694: [Build and test](https://github.com/demoanddemo/aboboo-next/actions/runs/50422756188) and [Repeat engine verification](https://github.com/demoanddemo/aboboo-next/actions/runs/50422756136) both completed successfully. This supersedes the post-merge pending status above; individual test counts were not rechecked. This documentation-only update requires its own CI verification. All remaining release gates stay open.
