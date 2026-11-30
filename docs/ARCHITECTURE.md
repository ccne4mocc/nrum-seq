# Architecture

## Runtime layers

```text
Host transport + automation
          |
          v
DrumParams (host-visible, automatable) ---> GenParams snapshot
                                                |
                                                v
                                      sequence::generate()
                                                |
                                   fixed-size Pattern [8 x 1024], 104464 bytes (64-bit)
                                                |
                                                v
                                        MIDI scheduler
                                   beat grid -> sample offsets
                                                |
                                                v
                                    MIDI NoteOn / NoteOff
                                   channel 10 -> drum rack

DrumParams + same GenParams snapshot ---> editor-side preview
                                                |
                                                v
                                      view::build() geometry
                                                |
                                                v
                                  Slint AppWindow + step matrix

DrumParams + host tempo ---> editor-side MIDI export
                                      |
                                      v
                            midi_export::smf() -> .mid
```

### Why this split

The reference `_AlgoNemLody` project has a strong seam between pure generation (`src/pattern.rs`), pure visualization geometry (`src/view.rs`), and Slint host glue (`src/editor.rs`). nrum seq preserves that seam and replaces pitch-oriented output with a multi-lane drum event matrix.

`sequence::Pattern` is a fixed 104464-byte data structure on 64-bit targets: eight hit arrays at up to 1024 steps, eight accent arrays, and the mode visualization state (CA history, logistic orbit, symbolic word, normalized pebble-box frames, and the Kuramoto phase bank). Algorithms are deterministic: parameter snapshots contain seed and a persisted variation counter; no entropy source is consulted during playback. Rotation and mirror are shared post-transforms and apply to every per-step array, including `orbit`, `theta`, `u`, the symbolic word, the CA history, the phase bank and the current step, so the playhead and every panel stay aligned with what is drawn. Rotation happens before mirror; a view that redraws generator geometry maps a display slot back through `view::src_index` (undo mirror, then rotation) instead of restating the formula.

## Audio/MIDI thread

`NrumSeq::process()` consumes upstream note events (this is a generator effect, not a MIDI thru). It reads host transport, tempo and position; if stopped, it can optionally use the free-run beat cursor. For each step boundary inside the current buffer it emits MIDI events with a sample offset derived from the host beat timeline. NoteOff is emitted before retriggering a lane, on expiry, during stop, and after a detected transport jump. Per-lane note numbers and velocities come from host parameters. The generator has no audio outputs.

The audio callback remains a bounded MIDI-event scheduler. It publishes current-step and auto-randomization requests through lock-free atomics; the editor applies requested randomized values through nice-plug's `ParamSetter`. Avoid moving view strings, `Vec` construction, Slint callbacks, or blocking work into the callback. The generator uses fixed-size patterns; the current GUI allocates model vectors on the editor/update side, which is acceptable.

Four runtime LFOs are evaluated from a host-beat clock. Hz LFOs (0.01–10 Hz) use `beat × 60 / BPM`; beat-synced LFOs use `beat / rate`. Swing is sampled at the nominal step beat; gate and velocity at the resolved onset. Pattern-shaping targets (Steps, Pulses, Rotate, Density, Seed, Osc phase/rate, CA rule, Probability, Symmetry, Max steps) are sampled once per loop through `gen_params_at()`, so the line changes at a loop boundary instead of every step. The unmodulated `gen_params()` snapshot drives change detection, keeping manual edits immediate. Modulation never writes a host parameter.

nrum seq emits MIDI from `process()` and declares note output. Settings can also export one loop of the current pattern as a Standard MIDI File; that path runs only on the editor thread. Live recording into a host clip remains host-dependent: hosts that support capturing MIDI from instrument/effect tracks can do it, while hosts that only record MIDI arriving on the track input cannot. Route the track to a drum instrument and use the host's normal MIDI-recording/printing workflow when you need more than one exported loop.

## MIDI export

`src/midi_export.rs` writes a format-0 Standard MIDI File at 480 PPQ on zero-based channel 9 (MIDI channel 10). The editor snapshots `DrumParams` through the same `gen_params()`/`generate()` path as the preview, then flattens one complete loop: enabled lanes only, lane notes and velocities, accent, gate and swing. Tempo comes from the last host tempo stored in `Shared::tempo_bits`, falling back to 120 BPM when the host has not reported one. Note-offs sort before note-ons at the same tick, so a retrigger cannot cut the incoming note.

The writer allocates a `Vec` for the track and event list; it is editor-only and never called
from `process()`. The export folder is typed, pasted or chosen with the system folder picker in
Settings, normalized to the host OS's separators (`C:/...` becomes `C:\...` on Windows), stored
in user-global settings, created if missing, and opened with `xdg-open`/`open`/`explorer` after a
successful write. An empty setting follows a writable per-user default (`~/Music/nrum-seq`,
`%USERPROFILE%\Music\nrum-seq` on Windows); a stored path equal to the current process working
directory (the value 1.0.x persisted on close) is treated as unset, and a folder that cannot be
written falls back to the per-user default and then the system temp folder. Because CLAP/VST3
expose no project-path API, the host process working directory is never used as a default.

## Parameters

| Parameter group | Parameters | Intended use |
|---|---|---|
| Pattern | `mode`, `steps` (1–1024), `max_steps` (64–1024), `round_steps`, `pulses`, `rotate`, `density`, `probability`, `velocity`, `regenerate_every`, `seed`, `generate`, `theme` | Pattern family, variation, and palette controls. `steps` is bounded by `max_steps` at generation time; the default ceiling is 256, and changing `max_steps` takes effect immediately because the `Pattern` arrays always hold 1024 steps. Mode selection raises the loop and, if needed, the ceiling to the mode's `Mode::min_steps` floor Regeneration counts complete pattern lengths and is evaluated at step boundaries; zero disables it |
| Randomization | `randomize_after_lengths` (0–256), `randomize_scope` (0–255) | Manual Randomize changes generator parameters immediately; automatic randomization queues a request every N complete pattern lengths while the custom editor is open, and zero disables it. `randomize_scope` is an eight-bit mask (Mode, Length, Rhythm, Tone, Clock, Phase, Acid, Feel); disabled groups keep their current values and randomize never touches swing. Draws come from mode-aware palettes (`src/randomize.rs`): lengths, the mode's own pulse vocabulary (Euclidean 3/5/7, Cellular 4/8/12/15, …), density/probability/velocity steps, always clamped to `pulse_limit` |
| Algorithm shape | `phase`, `osc_rate`, `osc_wave` (8 waveforms), `ca_rule`, `symmetry`, `markov_bias` | Mode-specific controls, shown in the GUI only when relevant to the selected mode; waveform ids and names come from the `OscWave` enum so new shapes append without renumbering host state. `symmetry` also selects the Cellular initial-state policy and the L-system grammar family; `markov_bias` packs four 2-bit transition biases. |
| Clock | `rate`, `gate`, `swing`, `freerun` | Beat grid, NoteOff duration, stopped-transport behavior |
| LFO | `lfoN_enabled`, `lfoN_wave`, `lfoN_rate_mode`, `lfoN_freq`, `lfoN_rate`, `lfoN_depth`, `lfoN_phase`, `lfoN_polarity` for N = 1–4; persisted `lfoN_links` masks | Four runtime LFOs. Hz (0.01–10) is the default speed, with beat sync as the alternative. Depth runs 0–200%, where 1.0 is the target's full range and 2.0 is overdrive that clips. Bipolar spans ±depth, unipolar 0..depth and unipolar negative −depth..0. Links are drag/drop targets stored as 16 target bits in one `u64` mask per LFO. Feel targets are sampled per note; generator targets at loop boundaries. Runtime modulation is not written back to host parameters and is not part of MIDI export |
| Lane state | `<lane>_on` | Host-automatable lane enable switches |
| Lane MIDI | `<lane>_note` | Configurable output note 0–127 |
| Lane velocity | `<lane>_velocity` | Lane base velocity multiplied by pattern accent |

## Where state lives

Two independent mechanisms, deliberately:

- **Project state** is owned by the host. `GuiContext::get_state`/`set_state` serialise every parameter plus any `#[persist]` field (`variation`, `lfo1_links`…`lfo4_links`, and `edit_overlay`), so mode, pattern settings, lane routing, LFO links and manual step edits all travel with the DAW project. `edit_overlay` is stored as a sparse list of edited cells; see `EDIT_OVERLAY.md`.
- **User-global settings** live in `src/globals.rs` and are written to `$XDG_CONFIG_HOME/nrum-seq/settings.json`, falling back to `$HOME/.config/nrum-seq/settings.json` when `XDG_CONFIG_HOME` is unset or empty (`%APPDATA%` on Windows). If neither a config home nor `HOME` is resolvable — a host launched from a bare systemd unit — settings do not persist rather than the editor failing. Only preferences that should follow the user across projects belong here: the colour theme, the editor scale, the LFO rack visibility, reduced motion and the MIDI export folder. The export folder stays unset unless the user chooses one, so it follows the per-user default. Loaded at editor open and applied over the host's state, so a project cannot pin a palette; written on a 750 ms debounce and forced once when the editor closes.

The consequence of theme being global is that host automation of `theme` will not survive an editor reopen. That is an accepted trade-off for a cosmetic setting.

The default palette is **Cyan** (host id `forest`, index 3); fresh projects and fresh global settings open there. **Amber** (id `aurora`, index 0), **Ice** (id `neon`, index 1) and **Magenta** (id `lava`, index 2) are the other phosphor stocks. The ids and their order are the stable host state; only the names and the ink sets changed with the Phase Field redesign. Palette values come from `Theme::colors()` and are pushed into named Slint tokens (`surface`, `control`, `text`, `border`, `cell-off`, `on-accent`, and the accents); new UI colours should use those tokens instead of hardcoded hex values so every palette stays legible. A persisted global theme or the project's `theme` parameter overrides the fresh default.

`MAX_STEPS` is 1024 and `max_steps` defaults to 256, so a fresh project pays a quarter of the old worst case. The user can still raise it to 1024 or lower it to 64; modes that need a longer horizon than the current ceiling raise it to their own floor when selected. Generation cost stays linear in the ceiling, and the modes that select a top-k subset rank through a fixed in-place array instead of an O(n²) scan. The ignored `bench_generation_at_max_steps` test measures the eight-lane worst case at 1024; run it before changing the cap.

`swing` (0–0.5) delays alternate steps by that fraction of a step in the beat domain, so 1/3 gives triplet feel. Because a swung step can fall past the block end, the scheduler keeps a persistent `next_step` cursor instead of re-deriving the step index from the host position each block; re-deriving silently dropped every deferred odd step. The cursor resets on stop, on `reset()`, and on a detected transport jump. NoteOff is derived from the swung onset, so gate length follows the shift.

`steps` is a float so the loop length can fall between grid cells. `round_steps` (on by default) snaps it to whole numbers; turning it off lets the loop wrap mid-cell, so each cycle starts a fraction of a step later and the pattern drifts against the step grid. `GenParams.steps` is always the whole-number cell count the generators fill, while `GenParams.length` carries the exact loop length; `cell_count()` in `src/lib.rs` is the single place that converts one to the other, and both the scheduler and the UI clamp through it.

`pulses` is mode-dependent: target count scaled by lane density for Euclidean, graph degree selector for Eulerian, generation index (0–15) for cellular automata, and target count/density control in distance and oscillator modes. Toussaint-distance and well-formed rhythms use integer circular boundary crossings, giving exactly `round(effective_pulses × density)` pre-probability hits per lane for any supported length; the well-formed mode distributes circular gaps that differ by at most one step. The L-system mode maps bounded parallel symbol rewriting into seeded hit decisions; Phase Shift repeats one maximally-even motif at circular lane offsets; Polyrhythm scales pulse counts by lane-specific integer ratios and distributes them with boundary crossings; Weighted Syncopation selects a density-scaled hit count from metrical/offbeat scores; Pebble Box uses `pulses` as the shaker-impulse count, `phase` as the gravity tilt, `osc_rate` as the physics substep count, `ca_rule` as gravity strength (`pebble::gravity()`) and `density` as the impact threshold. Xenakis Sieve uses `ca_rule` for the moduli, `symmetry`/`phase` for the residues, `pulses` for the number of union terms and `density` for how many members survive; Kuramoto Lanes uses `osc_rate` as coupling, `phase` as frequency spread, `pulses` as the target onset count and `density` as the per-lane weight. Document future mode-specific semantics when changing this mapping.

## Dependencies

`nice-plug` is pinned to a fork commit in `Cargo.toml` and `xtask/Cargo.toml`. The fork keeps the
`Editor::spawn(parent, ctx)` / raw-window-handle 0.5 editor model that `vendor/slint-baseview`
targets, and adds bounded state loading, parameter rescans after state load and tolerant VST3
activation before `setupProcessing()`. Do not move to crates.io `nice-plug 0.4.x` without replacing
the Slint adapter: 0.4 uses baseview 0.4's `SpawnedEditor`/`HostCallbacks` API.

## UI contracts

- `ViewNode` is a panel coordinate: coordinates and radius are in a 210×210 viewbox. The Slint panel renders that space at 300px: the paths scale through the viewbox, and the node rectangles multiply position, radius and font size by the same `px-per-unit` factor. Keep new geometry in the 210-unit space; do not pre-scale coordinates.
- `ViewNode.link-step` (`link-lane`, `link-len`) records the display step a mark came from, or -1 for pure structure (axes, state nodes). The matrix uses it for the signal x-ray: holding a cell lights the matching marks, holding a mark lights its cell, and unrelated marks recede only while a real link exists. The cache the pointer probe reads is rebuilt in `push_view`, never derived from the rendered model.
- The editor canvas is 860×768 at 100% (`base-width`/`base-height`); Settings can scale the whole editor to 60–100%, and the optional LFO rack adds 94px of height. There is no free-form resize. The pattern matrix uses a 14px natural cell width, scrolls horizontally as the pattern grows, and applies editor-only zoom multipliers for cell width and row height; the wheel scrolls vertically and Alt+wheel scrolls horizontally, and lane labels stay in a fixed left column and share the matrix's vertical scroll. Cell gaps and step lines collapse below a few pixels per step so the beat/bar grid stays legible at FIT zoom; grid strokes use theme text colours rather than the low-contrast border token. Zoom/pan are view state, not host parameters. Keep new geometry in this logical canvas; the host scale factor and the user scale are applied by the window backend. Hover descriptions live in the thin bottom status strip, not the header.
- Lane independence: when every lane derives from one shared curve, score or orbit, give each lane its own phase origin (as Euclidean, well-formed, raised-cosine and logistic do). Otherwise the highest-ranked or highest-amplitude steps coincide and all eight drums fire on one step in every variation.
- `StepCell` is one lane/step entry with hit state, playhead state, effective velocity, effective probability, hit override, edited flag, ratchet count and microtiming offset. The editor only publishes cells for current `steps`. Hit overrides are display-space and survive rotation, mirror and Generate; a forced-on hit bypasses probability and a forced-off hit always wins. Probability and accent overrides replace the corresponding value for that cell.
- Matrix edit modes are `HIT`, `PROB`, `ACC`, `CLR`, `RAT`, `TIME` and `GATE`; editing is disabled at mode 0 so normal scrolling is unaffected. `CLR ALL` clears the overlay, and undo/redo is editor-local and capped at 64 snapshots.
- Ratchets use at most 12 subdivisions per step so counts 1–4 divide evenly. A ratchet gate is capped to its own substep spacing, so one lane never needs polyphony. Microtiming is currently step-wide and positive-only in the scheduler; the editor writes the same offset to all eight lane cells.
- The LFO rack is a fixed 2×2 grid below the step matrix. Each `LfoCell` has a drag point, clickable enable name, waveform picker with a phase dot, Hz/BT chip, speed/depth/phase strips and a three-state polarity chip (bipolar / unipolar up / unipolar down).
- Slint 1.16 keeps `DragArea`/`DropArea` out of the public element set. Modulation links use a `TouchArea` on the LFO point, the `ModDrag` global and `ModRegistry` target rectangles; the editor hit-tests the newest visible rectangle on release.
- `ModView` publishes each target's base/effective value, depth band and hover summary. `OptSlider`/`NumBox` draw a low-opacity depth band plus an animated base→value bar. `ModHover` drives one tooltip below the hovered control; it has no TouchArea, so the parameter stays editable.
- The modulation matrix slides up from below, updates its `ModRow` model in place and removes a link with the row × button.
- `Mode` order is the grouped display order: 0 Euclidean, 1 Oscillator, 2 Raised-Cos Threshold, 3 Slowcat Rhythm, 4 Toussaint Distance, 5 Well-Formed Rhythm, 6 L-System Grammar, 7 Phase Shift / Reich, 8 Polyrhythm Stack, 9 Weighted Syncopation, 10 Euclidean-Swing, 11 Markov Walk, 12 Bernoulli, 13 Genetic Mutation, 14 Brownian Walk, 15 Levy Flight, 16 Logistic Map, 17 Pebble Box, 18 Kuramoto Lanes, 19 Reaction-Diffusion, 20 Lorenz, 21 Arnold Circle Map, 22 Tent Map, 23 Henon Map, 24 Cantor, 25 Cellular Automaton, 26 Life-like CA, 27 Eulerian, 28 Phyllotaxis, 29 Crystallographic, 30 Hilbert Curve, 31 Ulam Spiral Primes, 32 Xenakis Sieve, 33 Fibonacci, 34 Sturmian Word, 35 Vuza Canon, 36 Thue-Morse, 37 Rudin-Shapiro, 38 African Bell, 39 Phase Canon. It lives in `src/modes.rs` and is the single list: the host parameter, the generators and the panels all use the same enum, and a test pins each index the UI hardcodes to the mode it means. New modes append inside their group and to the matching `Mode::GROUPS` entry, so the host Generation Mode knob, the dropdown, the tick rail and the header wheel walk the same list. Stable `#[id]` values keep saved projects compatible, but reordering changes the normalized values used by existing mode automation. `Mode::GROUPS` labels and order are shared with nelody seq: Rhythm, Stochastic, Chaos / Physics, Fractal, Cellular, Geometric, Number Theory, Music Theory and Acid (nrum seq omits the empty Acid group).
- The header shows the DAW track name when the host reports one. It is captured on the host main thread (`initialize`, `track_context_changed`) into `Shared::track_name`; the editor never calls `GuiContext::track_name()` itself because the CLAP wrapper forwards that to the host on the calling thread, and the editor tick runs on the window thread.
- Host-stolen keys (VST3 only; the CLAP wrapper has no hook): `Editor::on_virtual_key_from_host` claims Backspace, Delete, arrows, Home/End, Return and Space only while a Slint text field has focus (`text-focused` in `app.slint`, published each frame as `Shared::text_focus`), queues them, and the editor tick replays them into Slint on the window thread. Any new text field must be added to `text-focused` or hosts will keep stealing its keys. Unverified in a real host.
- All UI controls call a parameter setter; the GUI must not become an independent source of sequencing state.
- Each mode draws a panel specific to its own algorithm. Where a panel needs the generator's arithmetic — the raised-cosine envelope and cutoff, the oscillator rank cutoff (read from the published `orbit` and `hit`), the modular distance, the Slowcat motif length, the syncopation score, the cellular generation selection, the pebble frames, the sieve classes, the Kuramoto phases — it reads that value from `Pattern` or from a helper exported by the generator module. A panel must never re-derive a generator's formula: two copies of one formula is how the previous oscillator cutoff line drifted away from the threshold the generator actually applied. Phyllotaxis and L-System export their phase/threshold/word helpers for exactly this reason. Sieve exports its residue classes and per-step membership; Kuramoto publishes its per-step phase bank and draws pointers, trails and the order-parameter vector from it. The word modes draw the published `lsym`/`orbit`; the walk, tent and Hénon panels draw `orbit`/`theta`/`u`, and read the map constants through `fibonacci_alpha`, `brownian_sigma`, `levy_alpha`/`levy_step_min`, `tent_mu`, `henon_a` and `arnold_coupling`. Phyllotaxis samples its rosette into at most 128 angular groups and aggregates the lanes there, so a 1024-step pattern stays a bounded drawing rather than 16k rectangles.
- Waveform names are not duplicated in Slint: `editor.rs` pushes `OscWave::variants()` into `wave-names`, the 2×4 picker grid renders that model, and `help.rs` reads `OscWave::ids()`. Adding a shape means appending an enum variant plus one shape function in `oscillator.rs`; the picker, help line and `WAVE_COUNT` test follow.
- The eight RANDOMIZE scope chips mirror the bits of `randomize_scope` (`lib.rs::scope`): Mode, Length, Rhythm, Tone, Clock, Phase, Acid, Feel. The chips are views of the host parameter, so automating the mask updates them and turning a group off preserves its current values.
- The phyllotaxis panel draws eight rosettes, one per lane, each with its own golden-angle phase and a colour from the active theme's eight-entry lane palette. `ViewNode.lane` is -1 for every other panel, so their single-colour drawing is unchanged.
- Credits and CLAP/VST3 metadata read the same `contact::*` constants (author and GitHub profile), so the Settings panel cannot disagree with the plug-in metadata. The contact email and support link were removed from the plug-in; the support link lives in the README.
- `Pattern.pebbles` stores normalized 0–255 `[x, y]` pairs per lane per step, not panel units; `view::build` maps them into the box. `Pattern.impact` stores which wall (left/right/top/bottom) the hit struck, because a frame records the end of the step after the bounce; the panel snaps hit nodes and flashes that wall. The Slint panel tweens node `x`/`y` for 120 ms, so Pebble Box pushes its eight nodes first and in lane order; other panels' nodes never move, so the tween is invisible there.
- The panel has three path slots (`edges`, `lines`, `hand`) and single-colour nodes, so a drawing that needs per-lane colour would require changing `ViewNode` and the Slint panel. Views stay within the existing slots until that is worth doing.

- Matrix cost is dominated by Slint layout and paint, not the Rust model. At 1024 steps `track_rows` builds in ~1.2 ms, while a debug-build software-renderer frame costs ~232 ms layout+first paint and ~105 ms repaint at 860x768. The ruler drops its beat-rule and bar-label repeater counts to zero when zoom hides them, because Slint instantiates a repeater body even when it is invisible. Virtualising off-screen columns is the remaining lever if 1024-step editing feels slow in a host.
- Reduced motion is a user-global preference (`reduce_motion` in `settings.json`), not project state, and is not a host parameter. It zeroes the panel node tweens, the register flash and the settings/matrix slides; `ModePanel` takes the flag as a property so the component keeps no global state.

## Extension points

The per-step edit overlay covers probability, accent, ratchets and microtiming without growing `Pattern`. Future per-lane microtiming needs a scheduler with lookahead for early events; per-lane lengths still need a pattern-contract change rather than a scheduler tweak.
