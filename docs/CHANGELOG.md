# Changelog

## 1.0.7 — Playback parity and release hygiene

- Automatic regeneration and randomization stay off when their base interval is `0`, even if an
  LFO is linked to the interval target.
- The release workflow waits for the Linux/Windows test jobs and the MSRV check before bundling,
  so a failed test cannot publish a release.
- Global settings are written through a unique temporary file and renamed into place, preventing
  two open editors from leaving a truncated `settings.json`.
- MIDI export filenames include the process id and nanosecond timestamp, so two instances cannot
  overwrite each other's file.
- The vendored editor backend no longer writes a debug line to the temp directory on every frame.
- Documentation and repository cleanup: corrected the resize/scale contract, settings list, mode
  counts and verification notes; removed the stale nice-plug migration note; untracked the local
  `.impeccable/` design-tool state; replaced personal test-fixture paths with neutral names.

## 1.0.6 — Mode order

- The host Generation Mode list now follows the numbered rail and grouped selector: 01 Euclidean
  through 40 Polymetric Phase Canon. The UI's mode labels, mode help and hardcoded indices were
  remapped to the new order.
- Stable `#[id]` values keep saved projects compatible. Existing mode automation lanes store
  normalized values, so they remap to the new order; re-save automation that must keep a specific
  mode.

## 1.0.5 — Live LFO rack and view scaling

- The LFO rack can be shown above the status strip from Settings; the editor grows by the rack
  height instead of overlaying the signal band.
- The editor can be scaled to 60, 70, 80, 90 or 100% from Settings. The window resizes with the
  scale, and the vendored Slint baseview patch maps the new logical size back to the host.
- Wheel events now use the pointer position, so the mode banner and tick rail receive their own
  scroll events; the rail steps modes on wheel and the LFO refresh follows the host clock.

## 1.0.4 — The Phosphor Field

- Text fields now support the system clipboard: Ctrl+C/Ctrl+V/Ctrl+X/select-all work in the
  parameter editors and the MIDI export folder, and clicking the editor claims keyboard focus in
  parented host windows so pasted text arrives.
- Settings can open the system folder picker for the MIDI export folder (`zenity`/`kdialog` on
  Linux, PowerShell's folder dialog on Windows). The field still accepts typed and pasted paths.
- Windows accepts `C:/Users/...` and `C:\Users\...` in the export folder, stores the native
  separator, and opens the written folder instead of Explorer's Documents fallback.
- The editor is redrawn as a field instrument: a 34px generator tick rail on the left, a phosphor
  banner, one large phase field, a one-column scrollable fader rack, and an eight-lane signal band.
- Parameters are thick measured faders with one square phosphor handle; the old gradient fills are
  gone.
- The four themes are four phosphor stocks — Cyan (default), Amber, Ice and Magenta — over one
  grammar. Host ids and their order are unchanged, so stored projects keep their palette slot.
- The mode list is a 40-mark tick rail as well as the grouped dropdown; the rail follows the same
  display order as the dropdown, and clicking a mark selects that generator.
- The step matrix follows the generated pattern length rather than the raw Steps slider. Long
  patterns keep a visible horizontal scrollbar, the status strip reports steps/bars/ceiling, and
  the playhead can reach the final cell.
- The matrix reads gate offset per lane instead of reusing lane 0, and long ring views sample hits
  across the whole pattern instead of thinning by step.
- The description, formula and fader labels/values are 2px larger, with a taller rack and ledger.
- Parameter faders are thicker: a 4px rail, 4px phosphor fill and a 10px square handle.
- The phase field takes 40% of the content width and the description/fader rack 60%, reducing the
  empty space beside the drawing.
- Wheel direction is inverted for mode switching, and the tick rail steps modes on wheel as well.
- Numeric parameter edits commit and close when focus moves elsewhere; the lane labels show their
  right-aligned MIDI note number, so each drum pad can be mapped to the lane it hears.
- The mode description is inset 6px from the top; description and formula type are 14px and 12px,
  and a long formula wraps to a second line instead of truncating after one.
- Square corners everywhere; circles only for plot nodes.
- The generator name is the only large type; chrome labels stay engraved 9px caps.
- No host parameter, generator or scheduler change.

## 1.0.3 — UI polish

- Fixed the edit-mode picker: the outside-click catcher no longer closes it before HIT, PROB, ACC or
  CLR can be selected, and the menu is tall enough for all eight options.
- The LFO rack and modulation matrix are hidden pending a rework of that UI. The LFO parameters,
  links and audio path are unchanged, and existing project links keep modulating.
- `probability` is applied exactly once, in the shared post-generation pass. Bernoulli, African
  Bell, Phase Canon, Reaction-Diffusion, Lorenz, Cantor, Genetic, Sturmian and Vuza no longer
  multiply by it internally, so `probability = 0.5` retains half the hits in every mode instead of
  a quarter. Their accent draw order changed with the removed rolls.
- Sketch and Lava palette values were corrected so composed text pairs pass WCAG AA: Sketch's
  first and third accents and its muted text are darker, Lava's third accent is lighter. A unit
  test now checks the pairs the UI actually composes.
- The UI is operable by keyboard: Tab and Shift+Tab move focus, the focused control draws a ring,
  and Space or Enter activates it. `G`, `R`, `S` and `Esc` are window shortcuts, ignored while a
  text field has focus.
- Max steps now edits through a draft and commits on Enter, blur or the +/- buttons instead of
  clamping on every keystroke.
- Screen readers remain unsupported because the vendored backend exposes no accessibility tree;
  see `docs/ACCESSIBILITY.md`.
- Type sizes lost their 7-8px floor: dense labels are now 9px and buttons, headers and settings
  copy 10px. Every toolbar, settings and numeric control is at least 24x24.
- The twelve edit-mode chips are now one `EDIT` chip opening a 2x4 mode grid, so the toolbar fits
  the larger targets and the matrix gains height.
- A focused control shows its hint in the status strip, so the instructions no longer require a
  mouse.
- Generate has one authored bloom animation, and a closed Settings drawer leaves the tab order.
- The matrix and the drawing are linked by a signal x-ray: a matrix step highlights the matching
  drawing mark, and a drawing mark highlights its matrix cell.
- Added `PRODUCT.md` and `DESIGN.md` to document the product intent and visual system.

## 1.0.2 — MIDI export folder fix

- MIDI export defaults to a writable per-user folder (`~/Music/nrum-seq`, or
  `%USERPROFILE%\Music\nrum-seq` on Windows) instead of the host process working directory. The
  folder is editable in Settings and stored in the user settings file; custom saved folders are
  preserved, a saved value that only repeats the legacy working directory is treated as unset, and
  a folder that cannot be written falls back to the per-user default and then the system temp
  folder.

## 1.0.1 — Documentation release

Documentation and packaging only; plug-in behaviour is unchanged from 1.0.0.

### Changed

- README: added a Download section with Linux and Windows install paths, a Motivation section
  and a link to the new website.
- Added `assets/og.png` social preview card.
- Added `.github/FUNDING.yml` for Buy Me a Coffee.
- Updated the host-identity note to refer to the 1.0.x line.

## 1.0.0 — Initial release

First release under the v1.0.0 version line. It includes all work previously tagged
v1.2.0–v1.3.1; those tags and releases were withdrawn. The entries below are kept for
provenance.

## 1.3.1 — Documentation cleanup

### Changed

- Consolidated the docs tree under a single index: architecture, reference mapping, edit overlay,
  LFO system, mode examples, verification, release checklist and changelog are the canonical
  current documents.
- Rewrote the nice-plug migration note against the current pin and moved verification results to
  `HOST_VERIFICATION.md`.
- Trimmed the fractal/geometric/cellular research to a future backlog; Life-like CA is marked
  implemented (mode 39).
- Pruned completed wishlist entries and refreshed host-verification counts and status.
- Updated the nrum architecture document for mode 39, the `GATE` edit mode and the current
  contact metadata.
- Split CI into tests and a tag-driven `Bundles` workflow that builds Linux/Windows artifacts and
  attaches them to the matching GitHub release.
- Updated the workflow actions to Node 24-compatible major versions and pinned Linux runners to
  Ubuntu 24.04.
- Replaced the README support text with a Buy Me A Coffee banner and removed the single-project
  derivation claim.

## 1.3.0 — Editor, randomize and release cleanup

### Added

- Unipolar-negative LFO polarity (downward only) beside bipolar and unipolar-up.
- LFO depth now runs 0–200%, where 100% is one full parameter range.
- Per-step edit overlay: hit overrides, probability, accent, ratchets (1–4), step-wide
  microtiming, **per-cell gate length**, `CLR ALL`, and editor-local undo/redo. Edits are project
  state and are applied in display space, so they survive Rotate, Mirror and Generate.
- Matrix navigation: horizontal/vertical zoom, `FIT`, native scrollbars, wheel-to-scroll
  vertically, Alt+wheel for horizontal panning, follow-mode centering and a lane-label column
  synchronized with the vertical scroll.
- Grid ruler with bar numbers, beat/bar separators and alternating bar shading.
- Rich step visuals: width = gate length, height = velocity, opacity = probability, one segment
  per ratchet, microtiming offset, and a playhead column highlight.
- Thin bottom status strip for hover descriptions, LFO status and export feedback.
- Built-in starting-point presets (House, Break, Poly, Deep, Glitch) that write ordinary host
  parameters.
- Lane labels show MIDI note numbers.
- Eight-lane phyllotaxis rosettes with a per-theme lane palette.
- Life-like cellular automaton mode (index 39): a 16×8 torus with Life, HighLife, Seeds, Day & Night and a dense survival rule, plus selectable initial shapes.
- Cellular initial-state policies, L-system grammar-family selection and four Markov transition bias fields.
- Mode-aware Randomize palettes: lengths, pulses, density, probability and velocity snap to
  musically legible sets, and the pulse vocabulary is keyed on the mode that survives the scope.
- CI workflow for Linux, macOS and Windows, plus a release checklist and host verification matrix.

### Changed

- The fresh default palette is now **Lava**; stored global themes and project parameters still
  override it.
- The matrix edit mode formerly labelled `LEN` is now `GATE`, matching the value it edits, with
  matching callback and drag-state names. Its snap selector now offers 1/4, 1/2, 3/4 or one step.
- Matrix cell gaps, step lines and beat/bar strokes adapt to zoom and use theme text colours, so
  the grid stays legible at FIT and in every palette.
- The plug-in credits and CLAP metadata now expose only the author and GitHub profile. The
  contact email and Buy Me a Coffee link moved out of the plug-in; the support link lives in the
  README.
- README rewritten as a quick-start overview; architecture, verification and research details
  stay in `docs/`.

### Fixed

- Reloading the editor no longer leaves the Sketch palette on screen: the first update tick now
  always publishes the persisted/global palette instead of treating the default UI index as
  already applied.
- Editor spawn diagnostics are only written when technical logging is enabled.
- MIDI export now expands per-step ratchets and keeps the substep gate inside its own spacing,
  matching the scheduler.
- Default ceiling is 256 steps instead of 1024. Selecting a mode raises the loop (and the
  ceiling, if it was lowered) to that mode's functionality floor: attractors, walks, word modes
  and the long-form figures ask for 24–81 steps while closed-form rhythms are untouched. Saved
  patterns and host automation are never rewritten.
- LFO depth 100% now modulates the full parameter range; it used to cover only half, so
  e.g. Swing at full depth never left 0–25% of its 0–50% range. The depth bands, hover
  percentages and docs follow the same scale.
- Slowcat lane 0 no longer tiles silence when the pattern is no longer than its first motif.
- Documentation now matches the reduced 256-step default ceiling.

### Tests

- Transport-aware scheduler harness covering block boundaries, one-sample blocks, swing,
  transport jumps, stop/reset NoteOffs, lane disable and one-step patterns.
- Allocation guards for both `generate()` and `Plugin::process()`.
- Targeted generator invariants for the modes that had only cross-mode coverage.
- Ratchet substep spacing, microtiming timing, edit-overlay precedence and preset bounds.


## 1.2.0 — LFO subsystem

### Added

- Four runtime LFOs with Hz (0.01–10) or beat-synced speed, waveform, depth, phase,
  bipolar/unipolar polarity and per-LFO enable.
- Drag/drop modulation links, a read-only matrix with per-row delete, depth bands and animated
  modulation bars on linked parameters, and a below-control hover summary.
- New `Gate` control in the feel row so it is user-editable and modulation-targetable.
- Floating LFO drag badge, waveform-shape picker for both oscillator and LFO slots, active
  styling for the bipolar/unipolar chip, and a timed LFO status line.
- Shared mode-group taxonomy with nelody seq: Rhythm, Stochastic, Chaos / Physics, Fractal,
  Cellular, Geometric, Number Theory, Music Theory and Acid (Acid is omitted here).

### Changed

- Renamed the plug-in to `nrum seq`. The CLAP ID is now `com.nrumseq.nrumseq` and the VST3
  class ID is `nrum-seq`; sessions created with the old IDs must replace the plug-in instance.
- Credit / Contact rows are flush, with no inter-row spacing.
- Mode entries in the mode picker are 11px (up 2px).
- LFO drag points are 28×26.
- Version is 1.2.0.

## 1.1.0 — nelody seq migration

### Added

- Six drum-adapted modes appended to the enum: Thue–Morse, Rudin–Shapiro, Brownian Walk,
  Levy Flight, Tent Map and Henon Map (indices 33–38).
- `select_spread` structural thinning, exact `fold01` reflection and lane onset-count helper.
- `view::src_index`, the inverse of the shared rotation/mirror transform.

### Fixed

- Rotation and mirror now reorder `theta` and `u` as well as every other per-step array.
  Arnold, Hilbert, Ulam, Bernoulli and Reaction-Diffusion panels no longer drift after Generate,
  Rotate or Mirror.
- Mode header wheel steps the grouped display order; the dropdown and wheel share one list.
- L-system expands far enough for 1024-step loops instead of repeating a 377-symbol word.
- Fibonacci uses the golden slope; density 1 lane 0 is the exact Fibonacci word.
- Logistic includes `variation` in its initial condition and the panel plots `(x, r·x·(1−x))`.
- Arnold fires on phase wraps instead of an unrelated random draw.
- Ulam walks a real square spiral from `phase`/`variation`, primes the cells and publishes the
  coordinates its panel draws.
- Hilbert now follows nelody seq's sampling: `pulses` selects the order, `phase` rotates by quarter
  turns, `seed` shifts the lane mapping, and the panel draws the same rotated curve.
- Arnold now matches nelody seq's parameter mapping: `pulses` is the rotation number Ω, `density`
  is the coupling K `(1−density)·1.4`, and `phase`/`seed` set the start.
- The seed control is hidden in modes whose generator never reads it (Oscillator, Well-Formed,
  Ulam, Thue–Morse, Rudin–Shapiro); it still affects the shared accent humanizer.
- Sieve thins its members evenly instead of ranking them by jitter.
- Cellular and Hilbert panels read the generator's own row/curve helpers.
- Neon is the fresh default theme; version 1.1.0 is shown in Settings.
- The header clock picker is labelled `CLOCK RATE` and matches nelody seq's field width.

### Behaviour changes

- Arnold, Ulam, Fibonacci, Hilbert and L-system patterns will sound different. Existing presets
  keep their host parameter values and mode indices; no migration is required.
- Mode names are pushed from Rust, so the UI no longer carries a second name list.
- The README demo GIF is regenerated from the real UI: an ignored test renders the window
  headlessly frame by frame. See `docs/README.md` for the command.
- GENERATE is the only accent-filled action in the header; RANDOMIZE is a secondary button. CLR
  ALL stays immediate because it is covered by the edit undo history.
- The shared control set (`TipTouch`, `HoverTip`, `FocusRing`, the modulation globals and their
  view structs) now lives in `ui/shared.slint`, with a pinned hash so the two products cannot
  drift silently.
- The matrix ruler drops its beat-rule and bar-label repeaters to zero when zoom hides them, so a
  long pattern no longer builds invisible bodies; the visible ruler is unchanged.
- Reduced motion is a new user-global setting. It stops the panel node tweens, the register flash
  and the settings slide.
- The matrix has a keyboard cursor: arrows move it, Home/End jump to the ends, and Enter applies
  the active edit mode (hit when none is selected). The cursor scrolls into view and its lane,
  step, velocity and probability are read out in the status strip.
- Controls declare accessibility roles and labels (button, slider, spinbox, with values and
  increment/decrement actions) so a future backend tree is correct from day one. Screen readers
  remain a decided gap; see `docs/ACCESSIBILITY.md`.
