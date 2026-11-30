# Host verification

This file records what has actually been exercised. A host is **verified** only when the
checklist in `RELEASE_CHECKLIST.md` has been run against the current build on that host/API/OS
combination. Everything else is **untested**, even when the plug-in bundles and scans.

## Build under test

- Version: 1.0.7
- Bundles: `target/bundled/nrum-seq.clap`, `target/bundled/nrum-seq.vst3`
- Build command: `cargo xtask bundle nrum-seq --release`
- Date: 2026-11-30

`cargo test`, `clap-validator` and `ldd -r` were re-run for 1.0.7. The manual host rows were last
run by hand against the 1.0.6 bundles on 2026-11-29: Windows 11 with the MinGW build and CachyOS
Linux with the native build. They were not repeated for 1.0.7. The `Build` workflow uploads an
MSVC build instead, which has still not been loaded on real Windows.

## Automated checks

| Check | Result | Notes |
|---|---|---|
| `cargo test --lib` | **pass** | 265 passed, 6 ignored (2026-11-30, Rust 1.99). |
| Carla CLAP discovery | **pass (1.0.6)** | `carla-discovery-native CLAP target/bundled/nrum-seq.clap` reports name `nrum seq`, label `com.nrumseq.nrumseq`, category `utility`, and the expected CLAP extensions (`clap.gui`, `clap.params`, `clap.latency`, …). Not re-run for 1.0.7. |
| Carla VST3 discovery | **pass (1.0.6)** | `carla-discovery-native VST3 target/bundled/nrum-seq.vst3` reports name `nrum seq`, label, maker, category `synth` and 84 input parameters. Requires the pinned nice-plug fork that defers activation until `setupProcessing()`. Not re-run for 1.0.7. |
| CLAP validator | **pass** | `clap-validator 0.4.1`: **33 passed, 0 failed, 11 skipped** (2026-11-30, 1.0.7 bundle). The pinned nice-plug fork bounds malformed state lengths and rescans parameter values after a state load. |
| Shared-library resolution | **pass** | `ldd -r` on the `.clap` and VST3 `.so`: no unresolved symbols or missing libraries (2026-11-30, 1.0.7 bundle). Hard dependencies are libc/libm/libgcc/libfontconfig plus their transitive libraries. |
| VST3 validator | **not run** | `pluginval` is not installed on the test machine. |

Category note: Carla reports `utility` for CLAP (`note-effect`) and `synth` for VST3
(`Instrument|Tools`). This is intentional. VST3 has no note-effect category, and the SDK defines
`Instrument` as "effect used as instrument (sound generator), not as insert"; Carla's SYNTH bucket
includes generators. Do not switch the VST3 category to `Fx` without a host re-test: an insert
category can change MIDI routing.

## Manual host matrix

| Host | Version | OS | API | Status | Notes |
|---|---|---|---|---|---|
| REAPER | 7.83 | CachyOS Linux x86_64 | CLAP | **verified on 2026-11-29** | Manual pass on the v1.0.6 native bundle. |
| REAPER | 7.83 | CachyOS Linux x86_64 | VST3 | **verified on 2026-11-29** | Manual pass on the v1.0.6 native bundle. |
| Bitwig Studio | installed | CachyOS Linux x86_64 | CLAP | **verified on 2026-11-29** | Manual pass on the v1.0.6 native bundle. |
| Bitwig Studio | installed | CachyOS Linux x86_64 | VST3 | **verified on 2026-11-29** | Manual pass on the v1.0.6 native bundle. |
| Ardour | installed | CachyOS Linux x86_64 | VST3 | **verified on 2026-11-29** | Manual pass on the v1.0.6 native bundle; Ardour does not host CLAP. |
| Carla | installed | Linux x86_64 | CLAP | untested | Discovery passes; load/editor/MIDI not exercised. |
| Carla | installed | Linux x86_64 | VST3 | untested | Discovery passes; host load/editor/MIDI not exercised. |
| REAPER | 7.83 | Windows 11 x64 (MinGW) | CLAP | **verified on 2026-11-29** | Manual pass on the v1.0.6 cross-compiled bundle. |
| REAPER | 7.83 | Windows 11 x64 (MinGW) | VST3 | **verified on 2026-11-29** | Manual pass on the v1.0.6 cross-compiled bundle. |
| Bitwig Studio | installed | Windows 11 x64 (MinGW) | CLAP | **verified on 2026-11-29** | Manual pass on the v1.0.6 cross-compiled bundle. |
| Bitwig Studio | installed | Windows 11 x64 (MinGW) | VST3 | **verified on 2026-11-29** | Manual pass on the v1.0.6 cross-compiled bundle. |
| REAPER | 7.83 | Windows x64 under Wine 11.5 | CLAP | **verified on 2026-10-28** | Historical row: cross-compiled MinGW build scans, loads, processes and shows the full editor. |
| REAPER | 7.83 | Windows x64 under Wine 11.5 | VST3 | **verified on 2026-10-28** | Historical row: same build; editor unbridged. |
| REAPER | 7.83 | Windows x64 | VST3 | **known failure in bridge mode** | Not retested in 1.0.6; run unbridged until the editor-parenting path is investigated. |
| macOS | — | macOS | CLAP/VST3 | untested | No macOS build has been produced or loaded. |

## Manual checklist per host/API

Run every row in `RELEASE_CHECKLIST.md` and record `pass`, `fail` or `n/a` with a note. Do not
mark a host verified from a successful scan alone.

The `Build` workflow runs tests on Linux and Windows on pushes to `main` and pull requests, and
builds Linux and Windows artifacts on `v*` tags or manual dispatch. The MinGW bundle is verified on
real Windows 11; MSVC artifacts are still unverified on real Windows hardware.

## Reproduce the automated checks

```sh
cargo xtask bundle nrum-seq --release
/usr/lib/carla/carla-discovery-native CLAP target/bundled/nrum-seq.clap
/usr/lib/carla/carla-discovery-native VST3 target/bundled/nrum-seq.vst3
```

If `clap-validator` is available:

```sh
clap-validator validate target/bundled/nrum-seq.clap
```

Use the unguarded release build for validation. The `assert_process_allocs` feature aborts when
nice-plug's own wrapper logs malformed host events from the audio thread; that is framework
behaviour, not this plug-in's code.

## State compatibility

The pinned nice-plug fork bounds malformed state lengths, rescans parameters after state load and
tolerates VST3 activation before `setupProcessing()`. `clap-validator` now passes its state tests.
Project and preset save/load still need a manual round-trip in at least one CLAP and one VST3 host;
a passing validator is not a substitute for that check.
