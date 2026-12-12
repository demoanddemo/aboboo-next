# Release acceptance gate

No release/closure until evidence exists for all P0 items. Draft PRs are not completion.

| Gate | Evidence required | State |
|---|---|---|
| Full build | npm install with lockfile; npm test; npm run build on CI | Pending |
| Media | Real WAV/MP3/MP4 import, playback, rate, A-B timing and cancellation; record actual loop error | Pending |
| Waveform | Zoom, pan, drag, undo/redo, large-file memory and performance | Pending |
| Subtitle | SRT/VTT/LRC/JSON fixtures, timing, split/merge, sentence navigation | Pending |
| Dictation | Hidden reference, full/cloze, word diff, history and clear | Logic verified; UI pending |
| Shadowing | Mic permission, recording, local storage/export, dual-track playback, pitch/rhythm | Pending |
| AI | Real local ASR/VAD on supported machine, editable segments, no unexpected upload | Pending |
| Course | Save/reopen/export/import projects without data loss | Pending |
| Desktop | Windows installer, offline first-run, permissions, regression | Pending |
| Feature parity | Test original program and reconcile differences, licenses and scope | Pending |

Keep evidence in PRs and this checklist; never infer tests passed from code presence. Scope: independent implementation, no proprietary resource copying. The initial browser prototype is not a Windows release.
