---
name: nrum seq
description: Algorithmic MIDI percussion in a phosphor field
colors:
  phosphor-cyan: "#6ff7d4"
  phosphor-amber: "#ffb44f"
  phosphor-ice: "#0b6b63"
  phosphor-magenta: "#ff6bd6"
  signal-blue: "#5aa8ff"
  signal-yellow: "#ffc45c"
  attention-red: "#ff5d45"
  field-black: "#071012"
  field-surface: "#081416"
  field-control: "#0b1719"
  field-hover: "#13272a"
  ink: "#d7f4ec"
  ink-muted: "#7f9a9b"
  rule: "#173034"
  cell-off: "#06100f"
  on-phosphor: "#071012"
  scrim: "#00000044"
  scrim-strong: "#00000066"
  lane-1: "#6ff7d4"
  lane-2: "#ffb44f"
  lane-3: "#5aa8ff"
  lane-4: "#ff6bd6"
  lane-5: "#ffc45c"
  lane-6: "#ff5d45"
  lane-7: "#a7f3e8"
  lane-8: "#b48ef0"
typography:
  poster:
    fontFamily: "system-ui, sans-serif"
    fontSize: "34px"
    fontWeight: 300
    letterSpacing: "2.4px"
  catalog:
    fontFamily: "system-ui, sans-serif"
    fontSize: "19px"
    fontWeight: 300
    letterSpacing: "3.4px"
  title:
    fontFamily: "system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 700
  body:
    fontFamily: "system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 400
  help:
    fontFamily: "system-ui, sans-serif"
    fontSize: "14px"
    fontWeight: 400
  math:
    fontFamily: "system-ui, sans-serif"
    fontSize: "12px"
    fontWeight: 400
  slider-label:
    fontFamily: "system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 400
  slider-value:
    fontFamily: "system-ui, sans-serif"
    fontSize: "13px"
    fontWeight: 400
  value:
    fontFamily: "system-ui, sans-serif"
    fontSize: "11px"
    fontWeight: 400
  caption:
    fontFamily: "system-ui, sans-serif"
    fontSize: "10px"
    fontWeight: 400
  label:
    fontFamily: "system-ui, sans-serif"
    fontSize: "9px"
    fontWeight: 400
    letterSpacing: "0.08em"
rounded:
  none: "0px"
  dot: "4px"
  knob: "0px"
  handle: "11px"
spacing:
  hairline: "1px"
  tight: "3px"
  row: "6px"
  panel: "8px"
  group: "14px"
  gutter: "16px"
components:
  action-generate:
    backgroundColor: "transparent"
    textColor: "{colors.phosphor-cyan}"
    rounded: "{rounded.none}"
    typography: "{typography.label}"
    width: "180px"
    height: "30px"
  action-secondary:
    backgroundColor: "transparent"
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.none}"
    typography: "{typography.label}"
    width: "104px"
    height: "30px"
  fader-row:
    backgroundColor: "transparent"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    typography: "{typography.value}"
    height: "30px"
  signal-cell:
    backgroundColor: "{colors.cell-off}"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
    typography: "{typography.label}"
  rail-tick:
    backgroundColor: "{colors.field-black}"
    textColor: "{colors.ink-muted}"
    rounded: "{rounded.none}"
    typography: "{typography.label}"
    width: "34px"
    height: "17px"
  signal-band:
    backgroundColor: "{colors.field-surface}"
    textColor: "{colors.ink}"
    rounded: "{rounded.none}"
---
# Design System: nrum seq
## Overview
**Creative North Star: "The Phosphor Field"**
nrum seq is a field instrument, not a dashboard and not a catalogue. The window is a dark
measurement surface: a narrow tick rail on the left, one live phase field, a rack of measured
parameter faders, and a signal band along the foot that records what the algorithm produced. The
phosphor is the only saturated light in the room; the rest is graphite, hairline rules and measured
type.

The 860x768 instrument (at 100%) is divided by work, not by cards: a 34px generator tick rail, a 58px
banner, a 318px phase field beside a 470px parameter rack, the eight-lane signal band, one action
row and one status strip. The field owns the air. The rack is deliberately dense; it is read down
the column like an instrument panel, not scanned like a dashboard.

**Key Characteristics:**
- Graphite field, phosphor cyan, one attention red, one signal amber.
- A 34px tick rail of generator marks; the active mark is a phosphor block.
- One large phase field, one two-column fader rack, one eight-lane signal band.
- 0px corners; circles only for plot nodes.

## Colors
One field black, three tonal floors, two working inks, and eight lane inks.

### Primary
- **Phosphor Cyan** (#6ff7d4): the default stock's machine ink. Active marks, the fader fill,
  the playhead, the primary action's outline and the current tick. It is the only light that
  leads the eye.
- **Phosphor Amber** (#ffb44f): the second stock and the secondary data series. Oscillators,
  linked parameters and non-critical state.
- **Phosphor Magenta** (#ff6bd6): the third stock; used for a second data series and alternate
  lanes, never as a warning.
- **Attention Red** (#ff5d45): stop, clipping, a capped loop, destructive actions. It never
  decorates.

### Neutral
- **Field Black** (#071012): the window ground. Never a panel fill.
- **Field Surface / Field Control / Field Hover** (#081416, #0b1719, #13272a): the three floors of
  the instrument. Surface is the signal band; control is a resting control; hover is the only
  hover fill.
- **Ink** (#d7f4ec) and **Ink Muted** (#7f9a9b): values and labels. Muted carries labels,
  annotations and the rack's secondary text.
- **Rule** (#173034): every hairline. It describes structure, never emphasis.
- **Cell Off** (#06100f): the resting signal cell. It must stay darker than control so hits read
  as marks.
- **On Phosphor** (#071012): the only text colour permitted on a phosphor fill.

### Lane Inks
Eight phosphor hues, assigned by lane index and never by user choice: cyan, amber, blue, magenta,
yellow, red, ice and violet. They exist so the field, the fader rack and the signal band can be read
without a legend. The Ice stock uses darker lane inks against its light field.

### Stocks
Four phosphor stocks share one grammar: **Cyan** (default), **Amber**, **Ice** and **Magenta**.
The host ids and their order are stable state; a stored project keeps its slot.

### Named Rules
**The One Light Rule.** At rest, the field carries one phosphor reading and one action outline.
Everything else is graphite or muted. Two saturated focal points means the hierarchy is wrong.
**The Signal Not Decor Rule.** A lane ink is data. If a saturated element does not encode a lane,
a value or a state the user can act on, it is a bug.
**The Solid State Rule.** A state fill is the phosphor at full opacity with on-phosphor text.
A faint tint behind a label is the defect.

## Typography
**Display Font:** system UI sans (no font asset ships; the family deliberately falls back)
**Body Font:** system UI sans
**Label Font:** the same face, differentiated by case, weight and tracking.
**Character:** A measurement face. The generator name is the only large type; everything else is
small, tracked and quiet. There is no display face and no italic decoration beyond the live
formula.

### Hierarchy
- **Poster** (300, 34px, 2.4px tracking): the active generator name only.
- **Catalog** (300, 19px, 3.4px tracking): reserved for a quieter second reading; not used at rest.
- **Title** (700, 14px): panel headings and the settings sheet.
- **Help** (400, 14px): the generator description, inset 6px from the top.
- **Math** (400, 12px, italic): the live formula, up to two lines.
- **Slider label** (400, 11px): the parameter name above each fader.
- **Slider value** (400, 13px): the parameter readout at the fader's right edge.
- **Body** (400, 11px): support copy in settings and empty states.
- **Value** (400, 11px): lane names and compact readouts.
- **Caption** (400, 10px): controls, chips and column headers.
- **Label** (400, 9px, 0.08em): engraved control labels and readout captions.

### Named Rules
**The One Name Rule.** Only the generator name is allowed to be large. A second heading at catalog
size is a hierarchy failure. Use case and tone, not size, for everything else.

## Layout
An 860x768 canvas at 100%. A 34px tick rail runs the full height on the left; the content starts at
50px. The banner holds the wordmark, the generator name and the one action row; a second line
carries the channel, the host sync and the clock. Below it, the 318px phase field takes 40% of the
content width, an 8px gutter separates it from the 470px fader rack. The eight-lane signal band
fills the width under both: 268px of rows, an 8px always-reserved scrollbar, one rule, a 34px
parameter ledger, an optional 94px LFO rack and a 20px status strip. The grouped mode menu is a
680×636 three-column list with no scroll, in the same display order as the numbered rail.

There are no breakpoints and no reflow. Spacing follows a 3/5/6/8/14/16 rhythm. The field is the
only region that gets air; the rack is dense by design.

## Elevation & Depth
Depth is tonal, not shadowed. The stack is field black → field surface → control → hover. Shadows
appear only on overlays that float above the window, always the same black at two blur sizes.

### Shadow Vocabulary
- **Popover** (`drop-shadow-blur: 12px; drop-shadow-color: #00000055; drop-shadow-offset-y: 3px`):
  anchored menus, the waveform picker, the edit grid.
- **Drawer** (`drop-shadow-blur: 16px; drop-shadow-color: #00000055; drop-shadow-offset-y: 4px`):
  the settings drawer.
- **Scrim** (`#00000044` popover, `#00000066` drawer): the dimming layer under a modal surface.

### Named Rules
**The Flat-At-Rest Rule.** Nothing inside the window carries a shadow. If a control appears to
float, it has been over-styled.
**The One Flash Rule.** Generate answers with one phosphor bloom across the panel: 70ms in, 450ms
out. Nothing else in the chrome animates; state changes land on contact.

## Shapes
Every corner is square. Faders, handles, keys, cells and chips are 0px radius; the only circles
are plot nodes. Borders are 1px and low-contrast. The recurring silhouette is the thick measured
fader and the numbered signal cell.

## Components
### Buttons
- **Shape:** square, 30px high. GENERATE is 180px with a 1px phosphor outline and a filled arrow
  key; RANDOMIZE is 104px with a muted outline; SETTINGS is a 30px square with a drawn mark. The
  banner's generator name is the one 34px poster mark.
- **Hover / Focus:** hover swaps to the control-hover fill; focus draws a 1px attention-red inset
  ring (the shared focus ring is blue; the red inset is the local contrast pair).

### Chips
- 22–24px high, square, 1px rule border, transparent fill, 9px tracked label.
- On is a solid phosphor fill with on-phosphor text. Off is transparent with muted text.

### Fader Row (signature)
A 27px measured entry: an engraved 11px label at the left and a 13px value at the right on one
line, a 4px rail at 19px across the range, a 4px phosphor fill from zero to the value, and one
10×10px square handle at the value. It is operated by press, drag, wheel or typed value. The rack
is 470×320 and does not scroll.

### Tick Rail
A 34px column of 40 generator marks. Inactive marks are 12×2px muted rules; the active mark is a
20×5px phosphor block. Clicking a mark selects that generator; hovering names it; the wheel steps
the display order over the whole rail.

### Signal Cell
A 30px row cell whose height encodes velocity, width encodes gate, fill opacity encodes probability
and internal segments encode ratchet. The lane ink is the mark; the alternating bar shading keeps
long patterns readable when zoomed out. The lane label carries the name and a right-aligned MIDI
note number. Sixteen steps fit the 688px lane area at 43px; longer patterns scroll.

### Settings
The drawer is a right-anchored 300px field-surface sheet with tracked 9px caps. It holds the theme,
presets, limits, interface, export and credits. The theme selector uses the same two-state chip
grammar, not a card.

## Do's and Don'ts
### Do:
- **Do** keep the field black and the rules one pixel.
- **Do** use phosphor for data and state only; keep the chrome graphite.
- **Do** give every lane its own phosphor ink and repeat it in the field and the signal band.
- **Do** let the generator name be the only large type.
- **Do** keep the 860x768 base placement; the window is the instrument at every scale preset.
### Don't:
- **Don't** use neon glow, gradients, glass, brushed metal or fake screws.
- **Don't** round a corner; 0px is the only radius, except plot nodes.
- **Don't** add cards, tabs or a dashboard; the instrument is one field.
- **Don't** use emoji or dingbat glyphs as icons; draw the mark.
- **Don't** let a decorative colour become a second focal point.
