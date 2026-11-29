# LFO system

nrum seq has four runtime LFOs in a 2×2 rack between the utility footer and the status strip.
The rack is off by default and enabled from **LFO RACK** in Settings. The LFOs never write host
parameters. They compute an effective value from the base parameter plus the linked LFO signals,
and the scheduler, preview and matrix all read that effective value. Link masks persist with the
project, so switching the rack off and on again resumes the same links.

## Signal model

```text
Hz mode:    phase = (seconds × frequency + phase_offset) mod 1
Beat mode:  phase = (beat / rate_beats + phase_offset) mod 1

wave = oscillator_value(waveform, phase)      // 0..1
Bipolar:          signal = depth × (2 × wave − 1)   // −depth..+depth
Unipolar:         signal = depth × wave             // 0..depth
Unipolar neg.:    signal = −depth × wave            // −depth..0
```

Depth runs 0–200%. Every waveform reaches both endpoints (the exponential shape is normalized
so it does not stop short), which keeps the mapped range exact.

Hz LFOs (0.01–10 Hz) use the host beat converted through the current tempo
(`beat × 60 / BPM`). Beat-synced LFOs divide the host beat by the beat rate. Transport jumps move
the LFO phase with the transport, and free-run uses the same clock. When transport is stopped and
free-run is off, the phase holds and the picker dot freezes. Clicking an LFO name disables it;
disabled LFOs keep their links but contribute zero signal.

## Applying a link

For a target range `[min, max]`:

```text
span  = max − min
value = clamp(base + Σ(signal_i × span for linked LFOs), min, max)
```

Integer targets round after summing. Depth 100% is one full parameter range, so a bipolar LFO
reaches both ends from any base; 200% is deliberate overdrive and clips at the ends. Unipolar
adds only above the base, unipolar negative only below it. Projects saved with the old
half-range scale sound twice as deep at the same depth value, because 100% now means the whole
range instead of half of it.

## Update cadence

| Targets | When sampled |
|---|---|
| Steps, Pulses, Rotate, Density, Seed, Osc phase/rate, CA rule, Probability, Symmetry, Max steps | Once per loop, then `sequence::generate()` runs from `gen_params_at()` |
| Swing | Per note, at the nominal step beat |
| Gate, Velocity | Per note, at the resolved onset |
| Regenerate after, Randomize after | Per block |

## Targets

Included numeric controls:

- Pattern: Steps, Pulses, Rotate, Density, Seed, Osc phase, Osc rate, CA rule, Probability,
  Symmetry, Max steps.
- Feel/scheduling: Swing, Gate, Velocity, Regenerate after, Randomize after.

Excluded: LFO parameters themselves, mode/rate/wave/theme pickers, boolean toggles, Randomize
scope and Variation. Lane note/velocity have no user-editable controls in the current UI, so they
are not targets yet.

## Link storage

Each LFO has a persisted `AtomicU64` mask (`lfo1_links`…`lfo4_links`). Bit
`1 << ModTarget::index` means the LFO is linked to that target; the current target set uses 16
bits. Reads in `process()` are relaxed and allocation-free. The matrix is the only link editor
besides drag/drop.

`lfoN_enabled` is a host parameter. Disabling an LFO keeps its links but contributes a zero
signal; the cell name is greyed out and the matrix/summary text reads `off`.

## Drag interaction

- Each LFO cell's colored point is a `TouchArea`. Pointer down/move updates `ModDrag` with the
  window-space position; pointer up calls `ModDrag.dropped(lfo, x, y)`.
- Every visible `OptSlider`/`NumBox` with a `mod-target` reports its window rectangle through the
  `ModRegistry` global. The editor stores the newest rectangle per target.
- On drop, the editor picks the newest visible rectangle containing the pointer, toggles the
  link, and updates the status line. Dragging onto an already-linked target removes the link.
- Registration is timer-driven (30 ms initial, 250 ms refresh); reading `absolute-position` from
  its own `changed` handler triggers a Slint 1.16 property-recursion panic.

## Feedback

`ModView` publishes each target's base/effective value, depth band and a linked-LFO summary.
Linked strips draw a low-opacity depth band plus a second animated base→value bar. Hovering a
linked strip shows a tooltip just below it with the LFO name, speed and signed contribution; the
tooltip has no TouchArea, so the parameter stays editable.

`Shared` publishes `last_beat`, `pattern_beat`, `lfo_phase[4]` and `lfo_running`. The editor
preview calls `gen_params_at(pattern_clock())`, matching the audio thread's loop snapshot. MIDI
export continues to use the base snapshot.

## Persistence and preview

Link masks are `#[persist]` fields, so they travel with the host project but are not host
parameters. The editor preview and the audio thread both read the same loop-boundary snapshot for
pattern-shaping targets. Feel and tuning targets are sampled per note. Modulation is a runtime
overlay: it is never written back to host parameters, automation or the exported MIDI file.

When transport is stopped and free-run is off, `lfo_running` is false and the picker dot freezes.
The matrix still shows the base values so the UI does not imply motion that is not happening.
