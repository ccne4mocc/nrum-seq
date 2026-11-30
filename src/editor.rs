//! Slint GUI adapter, following the reference project's separation between pure geometry and UI glue.
use crate::edits::{quantize_length, EditState, EditView};
use crate::folder_picker;
use crate::globals;
use crate::keys;
use crate::midi_export;
use crate::modulation::{format_target_value, target_in_mask, LfoClock, LFO_COUNT, LFO_MAX_HZ};
use crate::sequence::{generate_with, GenParams, Pattern, Rng, MAX_STEPS, MIN_MAX_STEPS, TRACKS};
use crate::view::{self, View};
use crate::{
    cell_count_for, scope, DrumParams, LfoPolarity, LfoRateMode, ModTarget, Mode, OscWave, Rate,
    Shared, Theme as PluginTheme,
};
use nice_plug::prelude::*;
use slint::platform::WindowEvent;
use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};
use slint_baseview::{default_gl_config, Size, SlintWindow, WindowHandle, WindowOpenOptions, WindowScalePolicy};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

slint::include_modules!();
const LANE_NAMES: [&str; TRACKS] = ["KICK", "SNARE", "CLOSED HAT", "OPEN HAT", "CLAP", "RIM", "LOW TOM", "PERC"];
const WIDTH: u32 = 860;
const HEIGHT: u32 = 768;
/// Six pixels of separation plus the 88px LFO rack inserted above the status strip.
const LFO_RACK_HEIGHT: u32 = 94;

/// Built-in starting points. These are editor conveniences, not host parameters: applying one
/// writes ordinary host parameters so the result remains automatable and saveable.
struct Preset {
    name: &'static str,
    mode: Mode,
    steps: f32,
    pulses: i32,
    density: f32,
    probability: f32,
    seed: f32,
}

const PRESETS: &[Preset] = &[
    Preset { name: "HOUSE", mode: Mode::Euclidean, steps: 16.0, pulses: 4, density: 0.88, probability: 1.0, seed: 0.271 },
    Preset { name: "BREAK", mode: Mode::Syncopation, steps: 16.0, pulses: 6, density: 0.72, probability: 0.92, seed: 0.413 },
    Preset { name: "POLY", mode: Mode::Polyrhythm, steps: 16.0, pulses: 8, density: 0.80, probability: 1.0, seed: 0.127 },
    Preset { name: "DEEP", mode: Mode::Slowcat, steps: 32.0, pulses: 5, density: 0.55, probability: 1.0, seed: 0.611 },
    Preset { name: "GLITCH", mode: Mode::Genetic, steps: 16.0, pulses: 7, density: 0.45, probability: 0.78, seed: 0.337 },
];

fn apply_preset(c: &Arc<dyn GuiContext>, p: &DrumParams, index: i32) {
    let Some(preset) = PRESETS.get(index.max(0) as usize) else { return; };
    set(c, &p.mode, preset.mode);
    // The preset's loop is a suggestion; the mode's functionality floor still wins.
    apply_mode_shape(c, p, preset.mode, preset.steps);
    let (steps, ceiling) = preset.mode.steps_for_mode(preset.steps, p.step_ceiling());
    let cells = cell_count_for(steps, p.round_steps.value(), ceiling);
    set(c, &p.pulses, preset.pulses.min(pulse_limit(preset.mode, cells)));
    set(c, &p.density, preset.density);
    set(c, &p.probability, preset.probability);
    set(c, &p.seed, preset.seed);
    p.variation.fetch_add(1, Relaxed);
}

/// Append one technical line to `nrum-seq.log`; GUI thread only, never the audio path.
fn log_line(text: &str) {
    use std::io::Write;
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    let Some(home) = home else { return };
    let path = PathBuf::from(home).join("nrum-seq.log");
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{}", text);
    }
}

pub fn create(params: Arc<DrumParams>, shared: Arc<Shared>) -> Box<dyn Editor> {
    // `size()` can be asked before `spawn`, so seed the runtime preferences here as well.
    let stored = globals::load();
    shared.lfo_enabled.store(stored.lfo_ui.unwrap_or(false), Relaxed);
    shared.ui_scale_percent.store(globals::ui_scale_percent(stored.ui_scale), Relaxed);
    Box::new(SlintEditor {
        params, shared,
        scale: Arc::new(AtomicU32::new(0)),
    })
}
struct SlintEditor {
    params: Arc<DrumParams>,
    shared: Arc<Shared>,
    /// Host DPI factor. `0` means "not reported yet".
    scale: Arc<AtomicU32>,
}

fn ui_scale_index(percent: u32) -> i32 {
    match percent {
        60 => 0,
        70 => 1,
        80 => 2,
        90 => 3,
        _ => 4,
    }
}

fn editor_size_for(lfo_on: bool, percent: u32) -> (u32, u32) {
    let user = percent.clamp(60, 100) as f32 / 100.0;
    let height = if lfo_on { HEIGHT + LFO_RACK_HEIGHT } else { HEIGHT };
    (
        (WIDTH as f32 * user).round() as u32,
        (height as f32 * user).round() as u32,
    )
}

fn mode_entries() -> Vec<ModeEntry> {
    let mut entries = Vec::new();
    for (g, modes) in crate::modes::GROUPS {
        entries.push(ModeEntry { group: SharedString::from(*g), index: -1, header: true });
        for mode in *modes {
            entries.push(ModeEntry { group: SharedString::from(*g), index: mode.to_index() as i32, header: false });
        }
    }
    entries
}

/// Grouped mode rows for the three-column selector. Host indices stay in `left`/`middle`/`right`.
fn mode_rows() -> Vec<ModeRow> {
    let entries = mode_entries();
    let mut rows = Vec::new();
    let mut i = 0;
    while i < entries.len() {
        if !entries[i].header {
            i += 1;
            continue;
        }
        rows.push(ModeRow { header: true, group: entries[i].group.clone(), left: -1, middle: -1, right: -1, has_middle: false, has_right: false });
        i += 1;
        let start = i;
        while i < entries.len() && !entries[i].header {
            i += 1;
        }
        let items = &entries[start..i];
        let mut j = 0;
        while j < items.len() {
            let has_middle = j + 1 < items.len();
            let has_right = j + 2 < items.len();
            rows.push(ModeRow {
                header: false,
                group: SharedString::default(),
                left: items[j].index,
                middle: if has_middle { items[j + 1].index } else { -1 },
                right: if has_right { items[j + 2].index } else { -1 },
                has_middle,
                has_right,
            });
            j += 3;
        }
    }
    rows
}

/// Height that exactly fits the mode list: 8px padding top and bottom, 18px group headers,
/// 24px mode rows and 4px between rows.
fn mode_menu_height(rows: &[ModeRow]) -> f32 {
    let headers = rows.iter().filter(|r| r.header).count();
    let modes = rows.len().saturating_sub(headers);
    16.0 + headers as f32 * 18.0 + modes as f32 * 24.0 + rows.len().saturating_sub(1) as f32 * 4.0
}

/// Snapshot the user-global settings out of the parameters, for `globals::save`.
fn global_settings(
    p: &DrumParams,
    shared: &Shared,
    scale: f32,
    midi_dir: &Mutex<String>,
    folder_touched: bool,
    migrated_from: Option<&str>,
) -> globals::GlobalSettings {
    let disk = globals::load();
    let current = midi_dir.lock().map(|d| d.clone()).unwrap_or_default();
    globals::GlobalSettings {
        theme: Some(p.theme.value().to_index()),
        scale: if scale > 0.0 { Some(scale) } else { None },
        midi_dir: midi_dir_to_save(folder_touched, current, disk.midi_dir.clone(), migrated_from),
        // Read from disk so a theme change cannot reset the motion preference.
        reduce_motion: disk.reduce_motion,
        // Live atomics, not disk: a toggle may have happened inside the write debounce.
        lfo_ui: Some(shared.lfo_enabled.load(Relaxed)),
        ui_scale: Some(shared.ui_scale_percent.load(Relaxed)),
    }
}

/// An editor that never touched the folder must not erase a path another instance set. A legacy
/// value is removed only while the file still holds exactly that legacy value.
fn midi_dir_to_save(
    touched: bool,
    current: String,
    disk: Option<String>,
    migrated_from: Option<&str>,
) -> Option<String> {
    let current = current.trim();
    if touched {
        return (!current.is_empty()).then(|| current.to_string());
    }
    match (migrated_from, disk) {
        (Some(legacy), Some(disk)) if Path::new(disk.trim()) == Path::new(legacy) => None,
        (Some(_), Some(disk)) => Some(disk),
        (Some(_), None) => None,
        (None, disk) => disk.filter(|d| !d.trim().is_empty()),
    }
}
struct SlintEditorHandle {
    window: WindowHandle,
    params: Arc<DrumParams>,
    shared: Arc<Shared>,
    scale: Arc<AtomicU32>,
    midi_dir: Arc<Mutex<String>>,
    folder_touched: Arc<AtomicBool>,
    migrated_from: Option<String>,
}
unsafe impl Send for SlintEditorHandle {}
impl Drop for SlintEditorHandle {
    fn drop(&mut self) {
        // Closing is the last chance to persist, so bypass the debounce. Read theme and scale
        // from live state here: a spawn-time snapshot would revert every change made during the
        // session. There is no snapshot field left to go stale.
        globals::save_now(&global_settings(
            &self.params,
            &self.shared,
            f32::from_bits(self.scale.load(Relaxed)),
            &self.midi_dir,
            self.folder_touched.load(Relaxed),
            self.migrated_from.as_deref(),
        ));
        // No text field exists any more, so host keys must go back to the host.
        self.shared.text_focus.store(false, Relaxed);
        if let Ok(mut queue) = self.shared.key_queue.lock() { queue.clear(); }
        self.window.close();
    }
}

fn set<P: Param>(ctx: &Arc<dyn GuiContext>, param: &P, value: P::Plain) {
    let setter = ParamSetter::new(ctx.as_ref());
    setter.begin_set_parameter(param);
    setter.set_parameter(param, value);
    setter.end_set_parameter(param);
}

/// Shared clamp for the slider and spin-box paths.
fn set_opt(c: &Arc<dyn GuiContext>, p: &DrumParams, key: i32, value: f32) {
    let snap = p.round_steps.value();
    // Host echo is asynchronous; use the value being set so dependent limits cannot lag a tick.
    if key == 14 {
        let cap = (value.round() as i32).clamp(MIN_MAX_STEPS as i32, MAX_STEPS as i32);
        set(c, &p.max_steps, cap);
        let cells = cell_count_for(p.steps.value(), snap, cap as usize);
        if p.steps.value() > cap as f32 { set(c, &p.steps, cap as f32); }
        if p.pulses.value() > cells { set(c, &p.pulses, cells); }
        if p.rotate.value() >= cells { set(c, &p.rotate, cells - 1); }
        return;
    }
    // `p.steps.value()` lags until the host echoes the set, so derive bounds from the value being set.
    let cap = p.step_ceiling();
    let cells = if key == 0 { cell_count_for(value, snap, cap) } else { p.cell_count() };
    let max_pulses = match p.mode.value() {
        Mode::Cellular => 15,
        Mode::Sieve => 2,
        Mode::Hilbert => 5,
        _ => cells,
    };
    match key {
        0 => {
            // Snap on: store a whole number so 16.37 cannot display as "16" while staying fractional.
            let v = value.clamp(1.0, cap as f32);
            set(c, &p.steps, if snap { v.round() } else { v });
            if p.pulses.value() > max_pulses { set(c, &p.pulses, max_pulses); }
            if p.rotate.value() >= cells { set(c, &p.rotate, cells - 1); }
        },
        1 => set(c, &p.pulses, (value.round() as i32).clamp(0, max_pulses)),
        2 => set(c, &p.rotate, (value.round() as i32).clamp(0, cells - 1)),
        3 => set(c, &p.density, value.clamp(0.0, 1.0)),
        4 => set(c, &p.seed, value.clamp(0.0, 1.0)),
        5 => set(c, &p.phase, value.clamp(0.0, 1.0)),
        6 => set(c, &p.osc_rate, value.clamp(0.125, 8.0)),
        7 => set(c, &p.ca_rule, (value.round() as i32).clamp(0, 255)),
        8 => set(c, &p.probability, value.clamp(0.0, 1.0)),
        9 => set(c, &p.velocity, value.clamp(0.01, 1.0)),
        10 => set(c, &p.regenerate_every, (value.round() as i32).clamp(0, 256)),
        11 => set(c, &p.symmetry, (value.round() as i32).clamp(1, 8)),
        12 => set(c, &p.randomize_after_lengths, (value.round() as i32).clamp(0, 256)),
        13 => set(c, &p.swing, value.clamp(0.0, 0.5)),
        15 => set(c, &p.gate, value.clamp(0.02, 1.0)),
        _ => {},
    }
}


fn lfo_enabled_param(p: &DrumParams, slot: i32) -> &BoolParam {
    match slot { 1 => &p.lfo1_enabled, 2 => &p.lfo2_enabled, 3 => &p.lfo3_enabled, _ => &p.lfo4_enabled }
}
fn lfo_wave_param(p: &DrumParams, slot: i32) -> &EnumParam<OscWave> {
    match slot { 1 => &p.lfo1_wave, 2 => &p.lfo2_wave, 3 => &p.lfo3_wave, _ => &p.lfo4_wave }
}
fn lfo_rate_mode_param(p: &DrumParams, slot: i32) -> &EnumParam<LfoRateMode> {
    match slot { 1 => &p.lfo1_rate_mode, 2 => &p.lfo2_rate_mode, 3 => &p.lfo3_rate_mode, _ => &p.lfo4_rate_mode }
}
fn lfo_freq_param(p: &DrumParams, slot: i32) -> &FloatParam {
    match slot { 1 => &p.lfo1_freq, 2 => &p.lfo2_freq, 3 => &p.lfo3_freq, _ => &p.lfo4_freq }
}
fn lfo_beat_param(p: &DrumParams, slot: i32) -> &FloatParam {
    match slot { 1 => &p.lfo1_rate, 2 => &p.lfo2_rate, 3 => &p.lfo3_rate, _ => &p.lfo4_rate }
}
fn lfo_depth_param(p: &DrumParams, slot: i32) -> &FloatParam {
    match slot { 1 => &p.lfo1_depth, 2 => &p.lfo2_depth, 3 => &p.lfo3_depth, _ => &p.lfo4_depth }
}
fn lfo_phase_param(p: &DrumParams, slot: i32) -> &FloatParam {
    match slot { 1 => &p.lfo1_phase, 2 => &p.lfo2_phase, 3 => &p.lfo3_phase, _ => &p.lfo4_phase }
}
fn lfo_polarity_param(p: &DrumParams, slot: i32) -> &EnumParam<LfoPolarity> {
    match slot { 1 => &p.lfo1_polarity, 2 => &p.lfo2_polarity, 3 => &p.lfo3_polarity, _ => &p.lfo4_polarity }
}

/// Per-mode pulse ceiling; `pulses` means different things per mode.
fn pulse_limit(mode: Mode, cells: i32) -> i32 {
    match mode {
        Mode::Cellular => 15,
        Mode::Sieve => 2,
        Mode::Hilbert => 5,
        _ => cells,
    }
}

/// Raise the loop and ceiling to a mode's step floor, then re-clamp everything that depends on
/// the loop length. Never lowers a value; only user-initiated mode changes call this.
fn apply_mode_shape(c: &Arc<dyn GuiContext>, p: &DrumParams, mode: Mode, steps: f32) {
    let (steps, ceiling) = mode.steps_for_mode(steps, p.step_ceiling());
    if ceiling != p.step_ceiling() { set(c, &p.max_steps, ceiling as i32); }
    if (steps - p.steps.value()).abs() > 1e-6 { set(c, &p.steps, steps); }
    let cells = cell_count_for(steps, p.round_steps.value(), ceiling);
    let limit = pulse_limit(mode, cells);
    if p.pulses.value() > limit { set(c, &p.pulses, limit); }
    if p.rotate.value() >= cells { set(c, &p.rotate, cells - 1); }
}

/// One mode-selection path for the grouped list and the mode-header wheel.
fn apply_mode(c: &Arc<dyn GuiContext>, p: &DrumParams, index: i32) {
    let last = <Mode as Enum>::variants().len() as i32 - 1;
    let mode = Mode::from_index(index.clamp(0, last) as usize);
    set(c, &p.mode, mode);
    apply_mode_shape(c, p, mode, p.steps.value());
    // The raised loop length is what the mode-specific counts must fit.
    let (steps, ceiling) = mode.steps_for_mode(p.steps.value(), p.step_ceiling());
    let max_pulses = pulse_limit(mode, cell_count_for(steps, p.round_steps.value(), ceiling));
    // Mode-specific default pulse count instead of inheriting the previous mode's value.
    let default_pulses = match mode {
        Mode::Cellular => 8,
        Mode::Eulerian => 2,
        Mode::Sieve => 1,
        Mode::PebbleBox => 4,
        _ => 5,
    };
    if p.pulses.value() == 0 { set(c, &p.pulses, default_pulses.min(max_pulses)); }
    let default_density = match mode {
        Mode::Bernoulli | Mode::Cantor => 0.3,
        Mode::Logistic | Mode::ReactionDiffusion => 0.7,
        _ => 0.65,
    };
    let default_phase = match mode {
        Mode::Phyllotaxis => 0.0,
        Mode::PhaseShift => 0.25,
        _ => 0.0,
    };
    if (p.density.value() - 0.65).abs() < 1e-4 { set(c, &p.density, default_density); }
    if p.phase.value().abs() < 1e-4 { set(c, &p.phase, default_phase); }
}

/// Editor-local undo stack for manual step edits. Host parameter changes are deliberately not
/// part of this history; they remain owned by the host's own undo and automation.
#[derive(Default)]
struct EditHistory {
    undo: Vec<EditState>,
    redo: Vec<EditState>,
}

impl EditHistory {
    const LIMIT: usize = 64;

    fn record(&mut self, state: EditState) {
        if self.undo.last().map(|last| &last.cells) == Some(&state.cells) { return; }
        self.undo.push(state);
        if self.undo.len() > Self::LIMIT { self.undo.remove(0); }
        self.redo.clear();
    }

    fn undo(&mut self, current: EditState) -> Option<EditState> {
        let previous = self.undo.pop()?;
        self.redo.push(current);
        Some(previous)
    }

    fn redo(&mut self, current: EditState) -> Option<EditState> {
        let next = self.redo.pop()?;
        self.undo.push(current);
        Some(next)
    }
}

struct Cache {
    gen_key: Option<GenParams>,
    pattern: Pattern,
    view_key: Option<(GenParams, i32, u8, [u32; TRACKS], [u8; TRACKS])>,
}
fn enabled_mask(p: &DrumParams) -> u8 {
    (0..TRACKS).fold(0u8, |m, i| m | (u8::from(p.track_enabled(i)) << i))
}
fn velocity_key(p: &DrumParams) -> [u32; TRACKS] {
    std::array::from_fn(|i| p.track_velocity(i).to_bits())
}
/// Editing a lane's MIDI note must refresh the label and the matrix row.
fn note_key(p: &DrumParams) -> [u8; TRACKS] {
    std::array::from_fn(|i| p.track_note(i))
}
fn rgb(c: [u8; 3]) -> slint::Color { slint::Color::from_rgb_u8(c[0], c[1], c[2]) }

/// One modulation drop target's window-space rectangle, reported by the Slint controls.
#[derive(Clone, Copy)]
struct ModRect {
    target: i32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    seq: u32,
}

/// Newest visible control under the pointer; registration order resolves overlaps after a reflow.
fn mod_target_at(rects: &[ModRect], x: f32, y: f32) -> Option<i32> {
    rects
        .iter()
        .filter(|rect| x >= rect.x && x <= rect.x + rect.w && y >= rect.y && y <= rect.y + rect.h)
        .max_by_key(|rect| rect.seq)
        .map(|rect| rect.target)
}

fn lfo_source_label(p: &DrumParams, slot: usize) -> String {
    let spec = p.lfo_spec(slot);
    if !spec.enabled {
        return format!("LFO {} · off", slot + 1);
    }
    let wave = <OscWave as Enum>::variants()[spec.wave.to_index()];
    let speed = match spec.rate_mode {
        LfoRateMode::Hz => crate::format_hz(spec.freq_hz),
        LfoRateMode::Beats => format!("{:.2} beats", spec.rate_beats),
    };
    let polarity = match spec.polarity { LfoPolarity::Bipolar => "±", LfoPolarity::Unipolar => "+", LfoPolarity::UnipolarNegative => "−" };
    format!("LFO {} · {wave} · {speed} · {polarity}", slot + 1)
}

fn matrix_rows(p: &DrumParams, clock: LfoClock, lfo_on: bool) -> Vec<ModRow> {
    let signals = p.lfo_signals_gated(clock, lfo_on);
    let mut rows = Vec::new();
    for slot in 0..LFO_COUNT {
        let mask = p.lfo_link_mask(slot);
        if mask == 0 { continue; }
        let source = lfo_source_label(p, slot);
        for target in ModTarget::ALL {
            if !target_in_mask(mask, target) { continue; }
            let base = p.target_value(target, &[0.0; LFO_COUNT]);
            let value = p.target_value(target, &signals);
            rows.push(ModRow {
                lfo: slot as i32 + 1,
                target_id: target.index() as i32,
                source: SharedString::from(source.as_str()),
                target: SharedString::from(target.label()),
                base: SharedString::from(format_target_value(target, base)),
                value: SharedString::from(format_target_value(target, value)),
                delta: SharedString::from(format!("{:+.2}", value - base)),
            });
        }
    }
    rows
}

/// Per-target overlay data: base/effective values, depth bands and the hover summary.
fn target_views(p: &DrumParams, clock: LfoClock, lfo_on: bool) -> Vec<ModTargetView> {
    let signals = p.lfo_signals_gated(clock, lfo_on);
    ModTarget::ALL
        .iter()
        .map(|target| {
            let target = *target;
            let base = p.target_value(target, &[0.0; LFO_COUNT]);
            let value = p.target_value(target, &signals);
            let (min, max) = p.target_range(target);
            let span = (max - min).max(1e-9);
            let base01 = ((base - min) / span).clamp(0.0, 1.0);
            let value01 = ((value - min) / span).clamp(0.0, 1.0);
            let mut parts = Vec::new();
            let mut depth_up = 0.0f32;
            let mut depth_down = 0.0f32;
            for slot in 0..LFO_COUNT {
                if !lfo_on || !target_in_mask(p.lfo_link_mask(slot), target) { continue; }
                let spec = p.lfo_spec(slot);
                if !spec.enabled {
                    parts.push(format!("LFO{} off", slot + 1));
                    continue;
                }
                // Depth is a share of the target range, so 1.0 is one full sweep.
                let depth = spec.depth.clamp(0.0, crate::modulation::LFO_MAX_DEPTH);
                match spec.polarity {
                    LfoPolarity::Bipolar => {
                        depth_up += depth;
                        depth_down += depth;
                    }
                    LfoPolarity::Unipolar => depth_up += depth,
                    LfoPolarity::UnipolarNegative => depth_down += depth,
                }
                let speed = match spec.rate_mode {
                    LfoRateMode::Hz if spec.freq_hz >= 10.0 => format!("{:.0}Hz", spec.freq_hz),
                    LfoRateMode::Hz if spec.freq_hz >= 1.0 => format!("{:.1}Hz", spec.freq_hz),
                    LfoRateMode::Hz => format!("{:.2}Hz", spec.freq_hz),
                    LfoRateMode::Beats => format!("{:.1}b", spec.rate_beats),
                };
                // The signal is already in target ranges, so × 100 is the signed percentage.
                let percent = signals[slot] * 100.0;
                parts.push(format!(
                    "LFO{} {speed} {}{:.0}%",
                    slot + 1,
                    if percent >= 0.0 { "+" } else { "" },
                    percent
                ));
            }
            ModTargetView {
                target: target.index() as i32,
                linked: !parts.is_empty(),
                base,
                value,
                min,
                max,
                base01,
                value01,
                depth_up: depth_up.min(1.0),
                depth_down: depth_down.min(1.0),
                lfo_text: SharedString::from(parts.join(" · ")),
                count: parts.len() as i32,
            }
        })
        .collect()
}

fn lfo_dot_y(p: &DrumParams, slot: usize, phase: f32) -> f32 {
    let wave = p.lfo_spec(slot).wave;
    4.0 + (1.0 - crate::sequence::oscillator_value(wave.to_index(), phase)) * 32.0
}

static RANDOMIZE_NONCE: AtomicU32 = AtomicU32::new(1);
static MOD_REG_SEQ: AtomicU32 = AtomicU32::new(1);

/// True when the RANDOMIZE scope allows this group bit.
fn scope_enabled(p: &DrumParams, bit: i32) -> bool { p.randomize_scope.value() & bit != 0 }

/// Randomize through nice-plug's parameter setter so host, UI and generator agree.
fn randomize_parameters(p: &DrumParams, ctx: &Arc<dyn GuiContext>) {
    let nonce = RANDOMIZE_NONCE.fetch_add(1, Relaxed);
    let variation = p.variation.fetch_add(1, Relaxed).wrapping_add(nonce);
    let mut rng = Rng::new(p.seed.value(), variation, 0xA1_60_D2_0A_5EED);

    // Draw the whole set in fixed order, then apply only allowed groups: enabling a group must
    // not change what another group received. Bounds follow the mode and length that survive.
    let mode = Mode::from_index(rng.below(<Mode as Enum>::variants().len()));
    let ceiling = p.step_ceiling();
    let cells = crate::randomize::length(ceiling, &mut rng);
    // Keep randomize on the grid; fractional spacing stays a deliberate user choice.
    let steps = cells as f32;
    // Bounds follow the values in force after the scope, so written counts stay in range.
    let mode_after = if scope_enabled(p, scope::MODE) { mode } else { p.mode.value() };
    let cells_after = if scope_enabled(p, scope::LENGTH) { cells } else { p.cell_count().max(1) as usize };
    let pulse_limit = match mode_after {
        Mode::Cellular => 15,
        Mode::Sieve => 2,
        Mode::Hilbert => 5,
        _ => cells_after,
    };
    let pulses = crate::randomize::pulses(
        mode_after,
        cells_after,
        pulse_limit.max(1) as usize,
        &mut rng,
    ) as i32;
    let rotate = rng.below(cells_after) as i32;
    let density = crate::randomize::pick(crate::randomize::DENSITIES, &mut rng);
    let seed = rng.unit();
    let phase = rng.unit();
    let osc_rate = 0.125 + (8.0 - 0.125) * rng.unit();
    let wave = OscWave::from_index(rng.below(crate::sequence::oscillator_wave_count));
    let ca_rule = rng.below(256) as i32;
    let symmetry = 1 + rng.below(8) as i32;
    let probability = crate::randomize::pick(crate::randomize::PROBABILITIES, &mut rng);
    let velocity = crate::randomize::pick(crate::randomize::VELOCITIES, &mut rng);
    let rate = Rate::from_index(rng.below(14));
    // Leave swing alone: it is a feel setting, not a generator setting.

    if scope_enabled(p, scope::MODE) { set(ctx, &p.mode, mode); }
    if scope_enabled(p, scope::LENGTH) { set(ctx, &p.steps, steps); }
    if scope_enabled(p, scope::RHYTHM) {
        set(ctx, &p.pulses, pulses);
        set(ctx, &p.rotate, rotate);
        set(ctx, &p.density, density.clamp(0.0, 1.0));
    }
    if scope_enabled(p, scope::TONE) { set(ctx, &p.seed, seed); }
    if scope_enabled(p, scope::PHASE) { set(ctx, &p.phase, phase); }
    if scope_enabled(p, scope::ACID) {
        set(ctx, &p.osc_rate, osc_rate);
        set(ctx, &p.osc_wave, wave);
        set(ctx, &p.ca_rule, ca_rule);
        set(ctx, &p.symmetry, symmetry);
    }
    if scope_enabled(p, scope::CLOCK) { set(ctx, &p.rate, rate); }
    if scope_enabled(p, scope::FEEL) {
        set(ctx, &p.probability, probability.clamp(0.0, 1.0));
        set(ctx, &p.velocity, velocity.clamp(0.01, 1.0));
    }
    // A randomized mode still needs its functionality floor; a drawn length that is already
    // long enough is kept.
    if scope_enabled(p, scope::MODE) || scope_enabled(p, scope::LENGTH) {
        let steps = if scope_enabled(p, scope::LENGTH) { steps } else { p.steps.value() };
        apply_mode_shape(ctx, p, mode_after, steps);
    }
}

/// Write one generated loop to the export folder and return the file path and whether a fallback
/// folder was used. Editor thread only.
fn write_midi_file(p: &DrumParams, bpm: f64, folder: &str) -> Result<(PathBuf, bool), String> {
    let configured = export_folder(folder);

    let gen = p.gen_params();
    let mut edits = EditView::default();
    p.edit_overlay.fill(&mut edits);
    let pattern = generate_with(&gen, &edits);
    let lanes = std::array::from_fn(|tr| midi_export::Lane {
        enabled: p.track_enabled(tr),
        note: p.track_note(tr),
        velocity: p.track_velocity(tr),
    });
    let settings = midi_export::ExportSettings {
        bpm,
        steps_per_beat: p.rate.value().steps_per_beat(),
        loop_steps: gen.length as f64,
        gate: p.gate.value() as f64,
        swing: p.swing.value() as f64,
        velocity: p.velocity.value(),
        offsets: std::array::from_fn(|step| edits.offset_at(0, step).max(0.0)),
        ratchets: std::array::from_fn(|tr| std::array::from_fn(|step| edits.ratchet_at(tr, step))),
        lengths: std::array::from_fn(|tr| {
            std::array::from_fn(|step| edits.length_at(tr, step).unwrap_or(0.0))
        }),
        lanes,
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // The process id separates instances; nanoseconds keep repeated exports distinct.
    let name = format!("nrum-seq-{stamp}-{}.mid", std::process::id());
    let bytes = midi_export::smf(&pattern, &settings);
    write_with_fallback(
        &configured,
        &globals::default_midi_dir(),
        &globals::temp_midi_dir(),
        &name,
        &bytes,
    )
}

/// Write `bytes` into the configured folder, then the per-user default, then the system temp
/// folder. Duplicate paths are attempted once. Returns the file path and whether a fallback was
/// used.
fn write_with_fallback(
    configured: &Path,
    fallback: &Path,
    temp: &Path,
    name: &str,
    bytes: &[u8],
) -> Result<(PathBuf, bool), String> {
    let attempts = [configured, fallback, temp];
    let mut first_error: Option<String> = None;
    let mut last_error: Option<String> = None;
    for (index, folder) in attempts.iter().enumerate() {
        if index > 0 && attempts[..index].contains(folder) {
            continue;
        }
        match write_into(folder, name, bytes) {
            Ok(path) => return Ok((path, index > 0)),
            Err(error) => {
                if first_error.is_none() {
                    first_error = Some(error.clone());
                }
                last_error = Some(error);
            }
        }
    }
    match (first_error, last_error) {
        (Some(first), Some(last)) if first != last => {
            Err(format!("{first}; fallback folders also failed: {last}"))
        }
        (Some(first), _) => Err(first),
        _ => Err("could not write the MIDI file".to_string()),
    }
}

fn write_into(folder: &Path, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("create {}: {e}", folder.display()))?;
    let path = folder.join(name);
    std::fs::write(&path, bytes).map_err(|e| format!("write {}: {e}", path.display()))?;
    Ok(path)
}

/// A stored folder is kept verbatim unless it is the literal legacy default: the process working
/// directory that 1.0.x persisted on close. That value is treated as unset and is removed on the
/// next save. Returns the folder plus the migrated legacy value, if any.
fn configured_midi_dir(stored: Option<String>) -> (String, Option<String>) {
    let Some(folder) = stored.filter(|d| !d.trim().is_empty()) else {
        return (String::new(), None);
    };
    let folder = normalize_folder_text(&folder);
    if is_legacy_working_directory(&folder) {
        (String::new(), Some(folder))
    } else {
        (folder, None)
    }
}

/// Accept a path copied from either desktop style. Explorer's "Copy as path" wraps the value in
/// quotes, and Windows reads forward slashes but its shell resolves them as a search/Documents
/// target when opening a folder, so the setting is stored with native separators.
fn normalize_folder_text(raw: &str) -> String {
    normalize_folder_for(raw, cfg!(windows))
}

fn normalize_folder_for(raw: &str, windows: bool) -> String {
    let mut text = raw.trim();
    if text.len() >= 2 {
        let bytes = text.as_bytes();
        let quoted = (bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\'');
        if quoted {
            text = text[1..text.len() - 1].trim();
        }
    }
    if windows {
        text.replace('/', "\\")
    } else {
        text.to_string()
    }
}

fn is_legacy_working_directory(folder: &str) -> bool {
    std::env::current_dir()
        .ok()
        .is_some_and(|cwd| Path::new(folder) == cwd)
}

/// The folder an export writes to: an empty setting means the per-user default.
fn export_folder(configured: &str) -> PathBuf {
    let configured = normalize_folder_text(configured);
    if configured.is_empty() {
        return globals::default_midi_dir();
    }
    if configured == "~" {
        if let Some(home) = globals::user_home() { return home; }
    }
    if let Some(rest) = configured.strip_prefix("~/").or_else(|| configured.strip_prefix("~\\")) {
        if let Some(home) = globals::user_home() { return home.join(rest); }
    }
    PathBuf::from(configured)
}

fn open_folder(path: &Path) {
    let opener = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    #[cfg(windows)]
    {
        // `explorer "C:/Users/..."` falls back to Documents instead of opening the folder.
        let target = normalize_folder_text(&path.to_string_lossy());
        let _ = std::process::Command::new(opener).arg(target).spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new(opener).arg(path).spawn();
    }
}

/// Store a folder change from the text field or the picker, saving it as a user preference.
/// Returns the normalized text so the caller can show exactly what exports will use.
fn remember_midi_folder(
    value: &str,
    dir: &Mutex<String>,
    touched: &AtomicBool,
    params: &DrumParams,
    shared: &Shared,
    scale: &AtomicU32,
) -> String {
    let text = normalize_folder_text(value);
    if let Ok(mut current) = dir.lock() {
        *current = text.clone();
    }
    touched.store(true, Relaxed);
    globals::save(&global_settings(
        params,
        shared,
        f32::from_bits(scale.load(Relaxed)),
        dir,
        true,
        None,
    ));
    text
}

/// Build the matrix model for the current pattern and playhead. Kept separate from the update
/// closure so layout fixtures and screenshot tests can render a real matrix.
fn track_rows(p: &DrumParams, pattern: &Pattern, gen_key: &GenParams, cur: i32) -> Vec<TrackRow> {
    let mut rows = Vec::with_capacity(TRACKS);
    for tr in 0..TRACKS {
        let enabled = p.track_enabled(tr);
        let cells = (0..pattern.steps).map(|i| {
            let hit_override = p.edit_overlay.hit(tr, i);
            let probability_override = p.edit_overlay.probability(tr, i);
            let edited = hit_override != 0
                || p.edit_overlay.accent(tr, i) != 0
                || probability_override != 255
                || p.edit_overlay.ratchet(tr, i) != 1
                || p.edit_overlay.offset(tr, i) != 0
                || p.edit_overlay.length(tr, i) != 0;
            StepCell {
                track: tr as i32,
                step: i as i32,
                hit: enabled && pattern.hit[tr][i],
                playing: cur == i as i32,
                velocity: (p.track_velocity(tr) * gen_key.velocity * pattern.accent[tr][i]).clamp(0.0, 1.0),
                probability: if probability_override == 255 {
                    gen_key.probability
                } else {
                    probability_override as f32 / 254.0
                },
                hit_override: hit_override as i32,
                edited,
                ratchet: p.edit_overlay.ratchet(tr, i) as i32,
                offset: p.edit_overlay.offset(tr, i).max(0) as i32,
                length: p.edit_overlay.length_at(tr, i).unwrap_or(p.gate.value()),
            }
        }).collect::<Vec<_>>();
        rows.push(TrackRow {
            index: tr as i32,
            name: SharedString::from(LANE_NAMES[tr]),
            enabled,
            // The matrix label shows this note, so a drumpad can be mapped to the lane it hears.
            note: p.track_note(tr) as i32,
            cells: ModelRc::new(VecModel::from(cells)),
        });
    }
    rows
}

#[derive(Clone, Copy)]
struct LinkMark { x: f32, y: f32, r: f32, lane: i32, step: i32, len: i32 }

/// Return the (lane, centre step) of the mark nearest a pointer position in the 210-unit
/// drawing space, or (-1, -1) when the pointer is not on a linked mark.
fn nearest_link(cached: &[LinkMark], ux: f32, uy: f32) -> (i32, i32) {
    let mut best: Option<(f32, i32, i32)> = None;
    for m in cached {
        let dx = m.x - ux;
        let dy = m.y - uy;
        let reach = m.r + 2.5;
        let d2 = dx * dx + dy * dy;
        if d2 <= reach * reach && best.is_none_or(|b| d2 < b.0) {
            best = Some((d2, m.lane, m.step + m.len.max(1) / 2));
        }
    }
    best.map(|(_, lane, step)| (lane, step)).unwrap_or((-1, -1))
}

/// Whether a held matrix cell has any drawing mark behind it. Empty cells keep the panel lit.
fn step_has_mark(cached: &[LinkMark], lane: i32, step: i32) -> bool {
    step >= 0 && cached.iter().any(|m| {
        step >= m.step
            && step < m.step + m.len.max(1)
            && (m.lane < 0 || m.lane == lane)
    })
}

fn push_view(ui: &AppWindow, v: &View, links: &Mutex<Vec<LinkMark>>) {
    // Update rows in place when the count is unchanged: replacing the model resets the repeater
    // and breaks Pebble Box's `animate x, y`.
    let model = ui.get_view_nodes();
    if model.row_count() == v.nodes.len() {
        for (i, n) in v.nodes.iter().enumerate() {
            let node = ViewNode {
                x: n.x, y: n.y, r: n.r, on: n.on, cur: n.cur, label: SharedString::from(n.label.as_str()),
                lane: if n.lane == u8::MAX { -1 } else { n.lane as i32 },
                link_lane: if n.link_lane == u8::MAX { -1 } else { n.link_lane as i32 },
                link_step: n.link_step,
                link_len: n.link_len.max(1),
            };
            if model.row_data(i).as_ref() != Some(&node) { model.set_row_data(i, node); }
        }
    } else {
        ui.set_view_nodes(ModelRc::new(VecModel::from(v.nodes.iter().map(|n| ViewNode {
            x: n.x, y: n.y, r: n.r, on: n.on, cur: n.cur, label: SharedString::from(n.label.as_str()),
            lane: if n.lane == u8::MAX { -1 } else { n.lane as i32 },
            link_lane: if n.link_lane == u8::MAX { -1 } else { n.link_lane as i32 },
            link_step: n.link_step,
            link_len: n.link_len.max(1),
        }).collect::<Vec<_>>())));
    }
    ui.set_view_edges(SharedString::from(v.edges.as_str()));
    ui.set_view_lines(SharedString::from(v.lines.as_str()));
    ui.set_view_hand(SharedString::from(v.hand.as_str()));
    // One compact list for the pointer probe; rebuilt only when the view itself changes.
    if let Ok(mut cached) = links.lock() {
        cached.clear();
        cached.extend(v.nodes.iter().filter(|n| n.link_step >= 0).map(|n| LinkMark {
            x: n.x, y: n.y, r: n.r,
            lane: if n.link_lane == u8::MAX { -1 } else { n.link_lane as i32 },
            step: n.link_step,
            len: n.link_len.max(1),
        }));
    }
}

impl Editor for SlintEditor {
    fn spawn(&self, parent: ParentWindowHandle, context: Arc<dyn GuiContext>) -> Box<dyn std::any::Any + Send> {
        // Load user-global preferences before showing project state so the theme follows the user.
        let stored = globals::load();
        // A previous editor instance may have left a key or a focus flag behind.
        self.shared.text_focus.store(false, Relaxed);
        if let Ok(mut queue) = self.shared.key_queue.lock() { queue.clear(); }
        // The host's live DPI factor wins over the last session's value; stored is only a fallback
        // for hosts that never call `set_scale_factor`.
        let live_scale = f32::from_bits(self.scale.load(Relaxed));
        let scale = if live_scale > 0.0 {
            live_scale
        } else {
            stored.scale.filter(|s| *s > 0.0).unwrap_or(0.0)
        };
        let lfo_ui = stored.lfo_ui.unwrap_or(false);
        let ui_percent = globals::ui_scale_percent(stored.ui_scale);
        self.shared.lfo_enabled.store(lfo_ui, Relaxed);
        self.shared.ui_scale_percent.store(ui_percent, Relaxed);
        let initial_user_scale = ui_percent as f32 / 100.0;
        let layout_height = if lfo_ui { HEIGHT + LFO_RACK_HEIGHT } else { HEIGHT };
        let reduce_motion = stored.reduce_motion.unwrap_or(false);
        // An empty folder follows the per-user default. 1.0.x persisted the process working
        // directory, so that exact value is treated as unset and dropped on the next save.
        let (initial_midi_dir, migrated_from) = configured_midi_dir(stored.midi_dir.clone());
        let midi_dir = Arc::new(Mutex::new(initial_midi_dir));
        let folder_touched = Arc::new(AtomicBool::new(false));
        let setup_folder_touched = folder_touched.clone();
        let update_folder_touched = folder_touched.clone();
        let update_migrated_from = migrated_from.clone();
        let setup_midi_dir = midi_dir.clone();
        let update_midi_dir = midi_dir.clone();
        // One system dialog at a time. Polled by the Slint timer instead of blocking the host.
        let folder_picker_state = Arc::new(Mutex::new(None::<folder_picker::FolderPicker>));
        let mod_rects = Arc::new(Mutex::new(Vec::<ModRect>::new()));
        let edit_history = Arc::new(Mutex::new(EditHistory::default()));
        let edit_history_step = edit_history.clone();
        let edit_history_clear = edit_history.clone();
        let edit_history_undo = edit_history.clone();
        let edit_history_redo = edit_history.clone();
        let setup_mod_rects = mod_rects.clone();
        // Keep the host factor even when `set_scale_factor` is never called; the close path reads it.
        if scale > 0.0 && self.scale.load(Relaxed) == 0 { self.scale.store(scale.to_bits(), Relaxed); }
        if let Some(theme) = stored.theme {
            // `from_index` falls back to the first variant, so a corrupt file cannot panic.
            let theme = PluginTheme::from_index(theme);
            let setter = ParamSetter::new(context.as_ref());
            setter.begin_set_parameter(&self.params.theme);
            setter.set_parameter(&self.params.theme, theme);
            setter.end_set_parameter(&self.params.theme);
        }
        let window_scale = if scale > 0.0 {
            WindowScalePolicy::ScaleFactor((scale * initial_user_scale) as f64)
        } else if initial_user_scale != 1.0 {
            WindowScalePolicy::ScaleFactor(initial_user_scale as f64)
        } else {
            WindowScalePolicy::SystemScaleFactor
        };
        let options = WindowOpenOptions {
            title: "nrum seq".to_string(), size: Size::new(WIDTH as f64, layout_height as f64),
            scale: window_scale,
            gl_config: Some(default_gl_config()),
        };
        let (setup_params, setup_ctx) = (self.params.clone(), context.clone());
        let setup_shared = self.shared.clone();
        let setup_scale = self.scale.clone();
        // Drawing marks that can answer the matrix x-ray, cached here so a pointer move never
        // walks (or clones) the Slint repeater model.
        let probe_links = Arc::new(Mutex::new(Vec::<LinkMark>::new()));
        let setup_links = probe_links.clone();
        // `spawn` returns before closures run and they must be `'static`, so clone shared state here.
        let setup = move |h: &slint_baseview::SlintWindowHandler<AppWindow>, _w: &mut slint_baseview::Window| {
            let ui = h.component();
            let scale_handle = h.scale_handle();
            let resize_queue = h.pending_resizes().clone();
            ui.set_reduce_motion(reduce_motion);
            ui.set_lfo_ui(lfo_ui);
            ui.set_ui_scale_index(ui_scale_index(ui_percent));
            let folder = setup_midi_dir.lock().map(|d| d.clone()).unwrap_or_default();
            ui.set_midi_folder(SharedString::from(folder));
            ui.set_midi_folder_placeholder(SharedString::from(
                globals::default_midi_dir().display().to_string(),
            ));
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_mode(move |v| apply_mode(&c, &p, v));
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_step_mode(move |delta| {
                    // Step the order the list is drawn in, not the raw host index.
                    apply_mode(&c, &p, p.mode.value().step_in_display_order(delta).to_index() as i32);
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_rate(move |v| set(&c, &p.rate, Rate::from_index(v.clamp(0, 13) as usize)));
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_apply_preset(move |index| apply_preset(&c, &p, index));
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_markov_bias(move |v| set(&c, &p.markov_bias, (v.round() as i32).clamp(0, 255)));
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_osc_wave(move |v| {
                    set(&c, &p.osc_wave, OscWave::from_index(v.clamp(0, OscWave::variants().len() as i32 - 1) as usize));
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_enabled(move |slot, enabled| {
                    set(&c, lfo_enabled_param(&p, slot), enabled);
                });
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_wave(move |slot, v| {
                    let wave = OscWave::from_index(v.clamp(0, OscWave::variants().len() as i32 - 1) as usize);
                    set(&c, lfo_wave_param(&p, slot), wave);
                });
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_rate_mode(move |slot, v| {
                    let mode = LfoRateMode::from_index(v.clamp(0, 1) as usize);
                    set(&c, lfo_rate_mode_param(&p, slot), mode);
                });
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_speed(move |slot, value| {
                    match lfo_rate_mode_param(&p, slot).value() {
                        LfoRateMode::Hz => set(&c, lfo_freq_param(&p, slot), value.clamp(0.01, LFO_MAX_HZ)),
                        LfoRateMode::Beats => set(&c, lfo_beat_param(&p, slot), value.clamp(0.25, 16.0)),
                    }
                });
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_depth(move |slot, value| set(&c, lfo_depth_param(&p, slot), value.clamp(0.0, crate::modulation::LFO_MAX_DEPTH)));
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_phase(move |slot, value| set(&c, lfo_phase_param(&p, slot), value.clamp(0.0, 1.0)));
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_lfo_polarity(move |slot, v| {
                    let polarity = LfoPolarity::from_index(
                        v.clamp(0, LfoPolarity::variants().len() as i32 - 1) as usize,
                    );
                    set(&c, lfo_polarity_param(&p, slot), polarity);
                });
            }
            {
                let rects = setup_mod_rects.clone();
                ui.global::<ModRegistry>().on_register(move |target, visible, x, y, w, h| {
                    if target < 0 { return; }
                    let mut rects = rects.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    rects.retain(|rect| rect.target != target);
                    if visible {
                        rects.push(ModRect { target, x, y, w, h, seq: MOD_REG_SEQ.fetch_add(1, Relaxed) });
                    }
                });
            }
            {
                let (rects, p, weak) = (setup_mod_rects.clone(), setup_params.clone(), ui.as_weak());
                ui.global::<ModDrag>().on_dropped(move |lfo, x, y| {
                    let target = { let rects = rects.lock().unwrap_or_else(|poisoned| poisoned.into_inner()); mod_target_at(&rects, x, y) };
                    let Some(target) = target.and_then(|i| ModTarget::from_index(i.max(0) as usize)) else { return; };
                    let slot = lfo.round().clamp(1.0, 4.0) as usize;
                    let linked = target_in_mask(p.lfo_link_mask(slot - 1), target);
                    p.set_lfo_link(slot - 1, target, !linked);
                    if let Some(ui) = weak.upgrade() {
                        ui.set_mod_status(SharedString::from(format!(
                            "LFO {slot} → {} {}",
                            target.label(),
                            if linked { "unlinked" } else { "linked" }
                        )));
                    }
                });
            }
            {
                let (p, weak) = (setup_params.clone(), ui.as_weak());
                ui.on_delete_mod(move |lfo, target_index| {
                    let slot = lfo.clamp(1, 4) as usize;
                    let Some(target) = ModTarget::from_index(target_index.max(0) as usize) else { return; };
                    p.set_lfo_link(slot - 1, target, false);
                    if let Some(ui) = weak.upgrade() {
                        ui.set_mod_status(SharedString::from(format!("LFO {slot} → {} removed", target.label())));
                    }
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_scope(move |bit| {
                    let mask = p.randomize_scope.value() ^ (1 << bit.clamp(0, 7));
                    set(&c, &p.randomize_scope, mask);
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_theme(move |v| set(&c, &p.theme, PluginTheme::from_index(v.max(0) as usize)));
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_set_opt(move |key, value| set_opt(&c, &p, key, value));
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_track(move |index| {
                    match index {
                        0 => set(&c, &p.kick_on, !p.kick_on.value()),
                        1 => set(&c, &p.snare_on, !p.snare_on.value()),
                        2 => set(&c, &p.closed_hat_on, !p.closed_hat_on.value()),
                        3 => set(&c, &p.open_hat_on, !p.open_hat_on.value()),
                        4 => set(&c, &p.clap_on, !p.clap_on.value()),
                        5 => set(&c, &p.rim_on, !p.rim_on.value()),
                        6 => set(&c, &p.low_tom_on, !p.low_tom_on.value()),
                        7 => set(&c, &p.perc_on, !p.perc_on.value()),
                        _ => {},
                    }
                });
            }
            {
                let (p, history) = (setup_params.clone(), edit_history_step.clone());
                ui.on_edit_step(move |track, step, mode| {
                    let lane = track.clamp(0, TRACKS as i32 - 1) as usize;
                    let last = (p.cell_count().max(1) - 1) as i32;
                    let step = step.clamp(0, last) as usize;
                    if let Ok(mut history) = history.lock() {
                        history.record(p.edit_overlay.snapshot());
                    }
                    let store = &p.edit_overlay;
                    match mode {
                        1 => store.set_hit(lane, step, match store.hit(lane, step) {
                            0 => 1,
                            1 => 2,
                            _ => 0,
                        }),
                        2 => store.set_probability(lane, step, match store.probability(lane, step) {
                            255 => 254,
                            254 => 191,
                            191 => 127,
                            127 => 64,
                            _ => 255,
                        }),
                        3 => store.set_accent(lane, step, match store.accent(lane, step) {
                            0 => 255,
                            255 => 191,
                            191 => 128,
                            _ => 0,
                        }),
                        4 => store.clear_cell(lane, step),
                        5 => store.set_ratchet(lane, step, match store.ratchet(lane, step) {
                            1 => 2,
                            2 => 3,
                            3 => 4,
                            _ => 1,
                        }),
                        6 => {
                            // Microtiming is step-wide; write the same offset to every lane so a
                            // later scheduler can stay one-event-per-step.
                            let next = match store.offset(0, step).max(0) {
                                0 => 16,
                                16 => 32,
                                32 => 64,
                                _ => 0,
                            };
                            for tr in 0..TRACKS { store.set_offset(tr, step, next); }
                        }
                        _ => {}
                    }
                });
            }
            {
                // A gate drag records one undo entry at pointer-down, then streams the value.
                let (p, history) = (setup_params.clone(), edit_history_step.clone());
                ui.on_edit_gate(move |track, step, value, begin| {
                    let lane = track.clamp(0, TRACKS as i32 - 1) as usize;
                    let last = (p.cell_count().max(1) - 1) as i32;
                    let step = step.clamp(0, last) as usize;
                    if begin {
                        if let Ok(mut history) = history.lock() {
                            history.record(p.edit_overlay.snapshot());
                        }
                    }
                    p.edit_overlay.set_length(lane, step, quantize_length(Some(value)));
                });
            }
            {
                let (p, history) = (setup_params.clone(), edit_history_clear.clone());
                ui.on_clear_edits(move || {
                    if let Ok(mut history) = history.lock() {
                        history.record(p.edit_overlay.snapshot());
                    }
                    p.edit_overlay.clear_all();
                });
            }
            {
                let (p, history) = (setup_params.clone(), edit_history_undo.clone());
                ui.on_undo_edit(move || {
                    let current = p.edit_overlay.snapshot();
                    if let Ok(mut history) = history.lock() {
                        if let Some(previous) = history.undo(current) {
                            p.edit_overlay.apply(&previous);
                        }
                    }
                });
            }
            {
                let (p, history) = (setup_params.clone(), edit_history_redo.clone());
                ui.on_redo_edit(move || {
                    let current = p.edit_overlay.snapshot();
                    if let Ok(mut history) = history.lock() {
                        if let Some(next) = history.redo(current) {
                            p.edit_overlay.apply(&next);
                        }
                    }
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_free_run(move || set(&c, &p.free_run, !p.free_run.value()));
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_invert(move || set(&c, &p.invert, !p.invert.value()));
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_mirror(move || set(&c, &p.mirror, !p.mirror.value()));
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_logging(move || set(&c, &p.logging, !p.logging.value()));
            }
            {
                // User-global, not project state: persist next to the theme and window scale.
                let weak = ui.as_weak();
                ui.on_toggle_reduce_motion(move || {
                    let Some(ui) = weak.upgrade() else { return };
                    let next = !ui.get_reduce_motion();
                    ui.set_reduce_motion(next);
                    let mut settings = globals::load();
                    settings.reduce_motion = Some(next);
                    globals::save(&settings);
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_generate_pressed(move || set(&c, &p.generate, !p.generate.value()));
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_randomize_pressed(move || randomize_parameters(&p, &c));
            }
            {
                // Signal x-ray, drawing -> matrix: find the cached mark nearest the pointer and
                // publish the display step it came from. The cache is rebuilt with the view, so
                // the link can never point at a stale node.
                let weak = ui.as_weak();
                let links = setup_links.clone();
                ui.on_probe_at(move |ux, uy| {
                    let Some(ui) = weak.upgrade() else { return; };
                    let mut found = (-1, -1);
                    if ux >= 0.0 {
                        let cached = links.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        found = nearest_link(&cached, ux, uy);
                    }
                    ui.set_probe_lane(found.0);
                    ui.set_probe_step(found.1);
                });
            }
            {
                // Signal x-ray, matrix -> drawing: only dim the panel when the held step has a
                // mark to point at. Empty cells leave the drawing exactly as it was.
                let weak = ui.as_weak();
                let links = setup_links.clone();
                ui.on_xray_hover(move |lane, step| {
                    let Some(ui) = weak.upgrade() else { return; };
                    let active = {
                        let cached = links.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        step_has_mark(&cached, lane, step)
                    };
                    ui.set_xray_active(active);
                });
            }
            {
                let (p, c) = (setup_params.clone(), setup_ctx.clone());
                ui.on_toggle_round_steps(move || set(&c, &p.round_steps, !p.round_steps.value()));
            }
            {
                let weak = ui.as_weak();
                let shared = setup_shared.clone();
                let queue = resize_queue.clone();
                ui.on_toggle_lfo_ui(move || {
                    let next = !shared.lfo_enabled.load(Relaxed);
                    shared.lfo_enabled.store(next, Relaxed);
                    let mut s = globals::load();
                    s.lfo_ui = Some(next);
                    s.ui_scale = Some(shared.ui_scale_percent.load(Relaxed));
                    globals::save(&s);
                    if let Some(ui) = weak.upgrade() {
                        ui.set_lfo_ui(next);
                        if !next { ui.set_matrix_open(false); }
                    }
                    let height = if next { HEIGHT + LFO_RACK_HEIGHT } else { HEIGHT };
                    queue.borrow_mut().push((WIDTH, height));
                });
            }
            {
                let weak = ui.as_weak();
                let shared = setup_shared.clone();
                let scale_handle = scale_handle.clone();
                let queue = resize_queue.clone();
                ui.on_set_ui_scale(move |index| {
                    let percent = match index { 0 => 60, 1 => 70, 2 => 80, 3 => 90, _ => 100 };
                    shared.ui_scale_percent.store(percent, Relaxed);
                    scale_handle.set_ratio(percent as f32 / 100.0 / initial_user_scale);
                    let mut s = globals::load();
                    s.ui_scale = Some(percent);
                    s.lfo_ui = Some(shared.lfo_enabled.load(Relaxed));
                    globals::save(&s);
                    if let Some(ui) = weak.upgrade() { ui.set_ui_scale_index(index); }
                    let height = if shared.lfo_enabled.load(Relaxed) { HEIGHT + LFO_RACK_HEIGHT } else { HEIGHT };
                    queue.borrow_mut().push((WIDTH, height));
                });
            }
            {
                let (p, dir, scale, touched, shared) = (
                    setup_params.clone(),
                    setup_midi_dir.clone(),
                    setup_scale.clone(),
                    setup_folder_touched.clone(),
                    setup_shared.clone(),
                );
                let weak = ui.as_weak();
                ui.on_set_midi_folder(move |value| {
                    remember_midi_folder(&value, &dir, &touched, &p, &shared, &scale);
                    if let Some(ui) = weak.upgrade() {
                        ui.set_export_status(SharedString::new());
                    }
                });
            }
            {
                let (p, dir, scale, touched, shared) = (
                    setup_params.clone(),
                    setup_midi_dir.clone(),
                    setup_scale.clone(),
                    setup_folder_touched.clone(),
                    setup_shared.clone(),
                );
                let weak = ui.as_weak();
                ui.on_commit_midi_folder(move |value| {
                    let text = remember_midi_folder(&value, &dir, &touched, &p, &shared, &scale);
                    if let Some(ui) = weak.upgrade() {
                        // Enter or leaving the field shows the path exports will actually use.
                        if ui.get_midi_folder().as_str() != text.as_str() {
                            ui.set_midi_folder(SharedString::from(text));
                        }
                        ui.set_export_status(SharedString::new());
                    }
                });
            }
            {
                let (dir, weak) = (setup_midi_dir.clone(), ui.as_weak());
                let picker = folder_picker_state.clone();
                ui.on_pick_midi_folder(move || {
                    let mut slot = picker.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    if slot.is_some() {
                        return;
                    }
                    let configured = dir.lock().map(|d| d.clone()).unwrap_or_default();
                    match folder_picker::spawn(&export_folder(&configured)) {
                        Ok(found) => {
                            *slot = Some(found);
                            if let Some(ui) = weak.upgrade() {
                                ui.set_picker_running(true);
                                ui.set_export_status(SharedString::new());
                            }
                        }
                        Err(message) => {
                            if let Some(ui) = weak.upgrade() {
                                ui.set_export_status(SharedString::from(message));
                            }
                        }
                    }
                });
            }
            {
                let (p, dir, scale, touched, shared) = (
                    setup_params.clone(),
                    setup_midi_dir.clone(),
                    setup_scale.clone(),
                    setup_folder_touched.clone(),
                    setup_shared.clone(),
                );
                let picker = folder_picker_state.clone();
                let weak = ui.as_weak();
                ui.on_poll_midi_folder(move || {
                    let state = {
                        let mut slot =
                            picker.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                        match slot.as_mut() {
                            Some(picker) => picker.poll(),
                            None => return,
                        }
                    };
                    if matches!(&state, folder_picker::State::Pending) {
                        return;
                    }
                    if let Ok(mut slot) = picker.lock() {
                        *slot = None;
                    }
                    let Some(ui) = weak.upgrade() else { return; };
                    ui.set_picker_running(false);
                    match state {
                        folder_picker::State::Folder(path) => {
                            let text = remember_midi_folder(
                                &path.to_string_lossy(),
                                &dir,
                                &touched,
                                &p,
                                &shared,
                                &scale,
                            );
                            if ui.get_midi_folder().as_str() != text.as_str() {
                                ui.set_midi_folder(SharedString::from(text));
                            }
                            ui.set_export_status(SharedString::new());
                        }
                        folder_picker::State::Cancelled => {}
                        folder_picker::State::Failed(message) => {
                            ui.set_export_status(SharedString::from(format!(
                                "Folder picker: {message}"
                            )));
                        }
                        folder_picker::State::Pending => {}
                    }
                });
            }
            {
                let (p, shared, dir) = (setup_params.clone(), setup_shared.clone(), setup_midi_dir.clone());
                let weak = ui.as_weak();
                ui.on_export_midi(move || {
                    let folder = dir.lock().map(|d| d.clone()).unwrap_or_default();
                    let attempted = if folder.trim().is_empty() { "default folder" } else { "configured folder" };
                    let bpm = match shared.tempo_bits.load(Relaxed) {
                        0 => 120.0,
                        bits => f32::from_bits(bits) as f64,
                    };
                    let status = match write_midi_file(&p, bpm, &folder) {
                        Ok((path, used_fallback)) => {
                            let used = path
                                .parent()
                                .map(Path::to_path_buf)
                                .unwrap_or_else(|| PathBuf::from("."));
                            open_folder(&used);
                            let name = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_else(|| path.display().to_string());
                            if used_fallback {
                                format!(
                                    "Exported {name} to {} ({attempted} could not be written)",
                                    used.display()
                                )
                            } else {
                                format!("Exported {name} to {}", used.display())
                            }
                        }
                        Err(e) => format!("Export failed: {e}"),
                    };
                    if let Some(ui) = weak.upgrade() {
                        ui.set_export_status(SharedString::from(status));
                    }
                });
            }
            // Waveform names and contact details come from Rust, so they cannot drift from metadata.
            ui.set_wave_names(ModelRc::new(VecModel::from(
                OscWave::variants().iter().map(|name| SharedString::from(*name)).collect::<Vec<_>>(),
            )));
            ui.set_wave_paths(ModelRc::new(VecModel::from(
                view::wave_icon_paths().into_iter().map(SharedString::from).collect::<Vec<_>>(),
            )));
            ui.set_mod_rows(ModelRc::new(VecModel::from(Vec::<ModRow>::new())));
            ui.set_mod_status(SharedString::new());
            ui.set_rate_names(ModelRc::new(VecModel::from(
                Rate::variants().iter().map(|name| SharedString::from(*name)).collect::<Vec<_>>(),
            )));
            ui.set_preset_names(ModelRc::new(VecModel::from(
                PRESETS.iter().map(|preset| SharedString::from(preset.name)).collect::<Vec<_>>(),
            )));
            ui.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
            // One grouped order shared with the header wheel; names are pushed from the enum.
            ui.set_mode_names(ModelRc::new(VecModel::from(
                Mode::variants().iter().map(|name| SharedString::from(*name)).collect::<Vec<_>>(),
            )));
            ui.set_rail_order(ModelRc::new(VecModel::from(
                Mode::display_order().iter().map(|mode| mode.to_index() as i32).collect::<Vec<_>>(),
            )));
            ui.set_mode_entries(ModelRc::new(VecModel::from(mode_entries())));
            let rows = mode_rows();
            ui.set_mode_menu_height(mode_menu_height(&rows));
            ui.set_mode_rows(ModelRc::new(VecModel::from(rows)));
            ui.set_settings_path(SharedString::from(crate::globals::config_path_display()));
            ui.set_credit_author(SharedString::from(crate::contact::AUTHOR));
            ui.set_credit_github(SharedString::from(crate::contact::GITHUB));
        };

        let cache = Arc::new(Mutex::new(Cache { gen_key: None, pattern: Pattern::default(), view_key: None }));
        let update_links = probe_links.clone();
        let (update_params, update_shared, update_cache, update_context) = (self.params.clone(), self.shared.clone(), cache, context.clone());
        // The update closure outlives `&self`, so it reads the scale through the atomic.
        let update_scale_cell = self.scale.clone();
        let last_randomize_request = AtomicU32::new(update_shared.randomize_request.load(Relaxed));
        // `u32::MAX` forces the first tick to publish whatever track name is already known.
        let last_track_rev = AtomicU32::new(u32::MAX);
        let update = move |h: &slint_baseview::SlintWindowHandler<AppWindow>, _window: &mut slint_baseview::Window| {
            let requested = update_shared.randomize_request.load(Relaxed);
            let previous = last_randomize_request.swap(requested, Relaxed);
            let pending = requested.wrapping_sub(previous).min(16);
            if pending > 0 {
                for _ in 0..pending {
                    randomize_parameters(&update_params, &update_context);
                }
            }
            if update_shared.regen_pulse.swap(false, Relaxed) {
                h.component().set_regen_pulse(true);
            }
            let p = &update_params;
            let ui = h.component();
            // Replay editing keys the host would otherwise have kept for itself.
            let forwarded = update_shared.key_queue.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default();
            for (key, down) in forwarded {
                let text: SharedString = key.slint_key().into();
                h.window().dispatch_event(if down { WindowEvent::KeyPressed { text } } else { WindowEvent::KeyReleased { text } });
            }
            let track_rev = update_shared.track_rev.load(Relaxed);
            if last_track_rev.swap(track_rev, Relaxed) != track_rev {
                let name = update_shared.track_name.lock().map(|n| n.clone()).unwrap_or_default();
                ui.set_track_name(SharedString::from(name.as_str()));
            }
            ui.set_mode(p.mode.value() as i32);
            let selected_theme = p.theme.value();
            let theme_index = selected_theme.to_index() as i32;
            let update_scale = f32::from_bits(update_scale_cell.load(Relaxed));
            if ui.get_theme_index() != theme_index {
                let colors = selected_theme.colors();
                let palette = ui.global::<Theme>();
                palette.set_c1(rgb(colors[0])); palette.set_c2(rgb(colors[1])); palette.set_c3(rgb(colors[2]));
                palette.set_hi(rgb(colors[3])); palette.set_bg1(rgb(colors[4])); palette.set_bg2(rgb(colors[5])); palette.set_bg3(rgb(colors[6]));
                palette.set_surface(rgb(colors[7])); palette.set_control(rgb(colors[8])); palette.set_control_hover(rgb(colors[9]));
                palette.set_text(rgb(colors[10])); palette.set_text_muted(rgb(colors[11])); palette.set_border(rgb(colors[12]));
                palette.set_cell_off(rgb(colors[13])); palette.set_on_accent(rgb(colors[14]));
                ui.global::<FocusRing>().set_color(rgb(colors[3]));
                palette.set_lanes(ModelRc::new(VecModel::from(
                    selected_theme.lanes().iter().map(|c| rgb(*c)).collect::<Vec<_>>(),
                )));
                ui.set_theme_index(theme_index);
                // Theme is user-global; persist it outside the project as it changes.
                globals::save(&global_settings(p, &update_shared, update_scale, &update_midi_dir, update_folder_touched.load(Relaxed), update_migrated_from.as_deref()));
            }
            let ceiling = p.step_ceiling() as f32;
            ui.set_max_steps(ceiling);
            // Show the Steps value the generator will use, even if the project stored one above the ceiling.
            ui.set_steps(p.steps.value().min(ceiling));
            ui.set_pattern_steps(p.gen_params().steps as i32);
            ui.set_round_steps(p.round_steps.value());
            ui.set_pulses(p.pulses.value() as f32);
            ui.set_rotate(p.rotate.value() as f32);
            ui.set_density(p.density.value());
            ui.set_probability(p.probability.value());
            ui.set_velocity(p.velocity.value());
            ui.set_gate(p.gate.value());
            ui.set_regenerate_every(p.regenerate_every.value() as f32);
            ui.set_randomize_after_lengths(p.randomize_after_lengths.value() as f32);
            ui.set_swing(p.swing.value());
            ui.set_scope_mode(scope_enabled(p, scope::MODE));
            ui.set_scope_length(scope_enabled(p, scope::LENGTH));
            ui.set_scope_rhythm(scope_enabled(p, scope::RHYTHM));
            ui.set_scope_tone(scope_enabled(p, scope::TONE));
            ui.set_scope_clock(scope_enabled(p, scope::CLOCK));
            ui.set_scope_phase(scope_enabled(p, scope::PHASE));
            ui.set_scope_acid(scope_enabled(p, scope::ACID));
            ui.set_scope_feel(scope_enabled(p, scope::FEEL));
            ui.set_seed(p.seed.value());
            ui.set_phase(p.phase.value());
            ui.set_osc_rate(p.osc_rate.value());
            ui.set_osc_wave(p.osc_wave.value().to_index() as i32);
            ui.set_ca_rule(p.ca_rule.value() as f32);
            ui.set_markov_bias(p.markov_bias.value() as f32);
            ui.set_symmetry(p.symmetry.value() as f32);
            ui.set_rate(p.rate.value() as i32);
            let lfo_on = update_shared.lfo_enabled.load(Relaxed);
            ui.set_lfo_ui(lfo_on);
            ui.set_ui_scale_index(ui_scale_index(update_shared.ui_scale_percent.load(Relaxed)));
            if !lfo_on && ui.get_matrix_open() { ui.set_matrix_open(false); }
            let live_clock = update_shared.lfo_clock();
            let views = target_views(p, live_clock, lfo_on);
            let mod_model = ui.global::<ModView>().get_targets();
            if mod_model.row_count() == views.len() {
                for (i, view) in views.iter().enumerate() {
                    if mod_model.row_data(i).as_ref() != Some(view) {
                        mod_model.set_row_data(i, view.clone());
                    }
                }
            } else {
                ui.global::<ModView>().set_targets(ModelRc::new(VecModel::from(views)));
            }
            ui.set_lfo_running(update_shared.lfo_running.load(Relaxed));
            for slot in 0..LFO_COUNT {
                let phase = f32::from_bits(update_shared.lfo_phase[slot].load(Relaxed));
                let dot_y = lfo_dot_y(p, slot, phase);
                match slot {
                    0 => {
                        ui.set_lfo1_enabled(p.lfo1_enabled.value());
                        ui.set_lfo1_wave(p.lfo1_wave.value().to_index() as i32);
                        ui.set_lfo1_rate_mode(p.lfo1_rate_mode.value().to_index() as i32);
                        ui.set_lfo1_freq(p.lfo1_freq.value());
                        ui.set_lfo1_rate(p.lfo1_rate.value());
                        ui.set_lfo1_depth(p.lfo1_depth.value());
                        ui.set_lfo1_phase(p.lfo1_phase.value());
                        ui.set_lfo1_polarity(p.lfo1_polarity.value().to_index() as i32);
                        ui.set_lfo1_anim_phase(phase);
                        ui.set_lfo1_dot_y(dot_y);
                    }
                    1 => {
                        ui.set_lfo2_enabled(p.lfo2_enabled.value());
                        ui.set_lfo2_wave(p.lfo2_wave.value().to_index() as i32);
                        ui.set_lfo2_rate_mode(p.lfo2_rate_mode.value().to_index() as i32);
                        ui.set_lfo2_freq(p.lfo2_freq.value());
                        ui.set_lfo2_rate(p.lfo2_rate.value());
                        ui.set_lfo2_depth(p.lfo2_depth.value());
                        ui.set_lfo2_phase(p.lfo2_phase.value());
                        ui.set_lfo2_polarity(p.lfo2_polarity.value().to_index() as i32);
                        ui.set_lfo2_anim_phase(phase);
                        ui.set_lfo2_dot_y(dot_y);
                    }
                    2 => {
                        ui.set_lfo3_enabled(p.lfo3_enabled.value());
                        ui.set_lfo3_wave(p.lfo3_wave.value().to_index() as i32);
                        ui.set_lfo3_rate_mode(p.lfo3_rate_mode.value().to_index() as i32);
                        ui.set_lfo3_freq(p.lfo3_freq.value());
                        ui.set_lfo3_rate(p.lfo3_rate.value());
                        ui.set_lfo3_depth(p.lfo3_depth.value());
                        ui.set_lfo3_phase(p.lfo3_phase.value());
                        ui.set_lfo3_polarity(p.lfo3_polarity.value().to_index() as i32);
                        ui.set_lfo3_anim_phase(phase);
                        ui.set_lfo3_dot_y(dot_y);
                    }
                    _ => {
                        ui.set_lfo4_enabled(p.lfo4_enabled.value());
                        ui.set_lfo4_wave(p.lfo4_wave.value().to_index() as i32);
                        ui.set_lfo4_rate_mode(p.lfo4_rate_mode.value().to_index() as i32);
                        ui.set_lfo4_freq(p.lfo4_freq.value());
                        ui.set_lfo4_rate(p.lfo4_rate.value());
                        ui.set_lfo4_depth(p.lfo4_depth.value());
                        ui.set_lfo4_phase(p.lfo4_phase.value());
                        ui.set_lfo4_polarity(p.lfo4_polarity.value().to_index() as i32);
                        ui.set_lfo4_anim_phase(phase);
                        ui.set_lfo4_dot_y(dot_y);
                    }
                }
            }
            if ui.get_matrix_open() {
                let rows = matrix_rows(p, live_clock, lfo_on);
                let model = ui.get_mod_rows();
                if model.row_count() == rows.len() {
                    for (i, row) in rows.iter().enumerate() {
                        if model.row_data(i).as_ref() != Some(row) {
                            model.set_row_data(i, row.clone());
                        }
                    }
                } else {
                    ui.set_mod_rows(ModelRc::new(VecModel::from(rows)));
                }
            }
            ui.set_free_run(p.free_run.value());
            ui.set_invert_on(p.invert.value());
            ui.set_mirror_on(p.mirror.value());
            ui.set_logging_on(p.logging.value());
            ui.set_generate_on(p.generate.value());
            let gen_key = p.gen_params_at_with(update_shared.pattern_clock(), lfo_on);
            let cur = update_shared.current_step.load(Relaxed);
            ui.set_current_step(cur);
            let steps_per_beat = p.rate.value().steps_per_beat().max(1.0);
            ui.set_steps_per_beat(steps_per_beat.round() as i32);
            ui.set_steps_per_bar((steps_per_beat * 4.0).round() as i32);
            let mask = enabled_mask(p);
            let vel_key = velocity_key(p);
            let note_key = note_key(p);
            let mut c = update_cache.lock().unwrap_or_else(|poisoned| {
                log_line("WARNING: update cache mutex was poisoned; recovering its inner state");
                poisoned.into_inner()
            });
            if c.gen_key != Some(gen_key) {
                let mut edits = EditView::default();
                p.edit_overlay.fill(&mut edits);
                c.pattern = generate_with(&gen_key, &edits);
                ui.set_mode_math(SharedString::from(crate::help::math(&gen_key)));
                if p.logging.value() {
                    log_line(&format!(
                        "mode={:?} steps={} density={:.2} probability={:.2} seed={:.3} rotate={} invert={} mirror={}",
                        gen_key.kind, gen_key.steps, gen_key.density, gen_key.probability,
                        gen_key.seed, gen_key.rotate, gen_key.invert, gen_key.mirror,
                    ));
                }
                c.gen_key = Some(gen_key);
            }
            // Read after the replayed keys were dispatched, so the host hook sees fresh focus.
            let text_focused = ui.get_text_focused();
            update_shared.text_focus.store(text_focused, Relaxed);
            // While a field is editing, keep the host from acting on the same keys too. Without
            // this, Ctrl+V reaches the DAW's own paste shortcut as well as the plug-in.
            h.set_prevent_key_event_propagation(text_focused);
            // The matrix must follow the generated pattern, not the raw Steps slider: LFO or a
            // ceiling change can make the effective length shorter than the stored value.
            ui.set_pattern_steps(c.pattern.steps as i32);
            let cur = if cur < 0 { cur } else { cur.min(c.pattern.steps as i32 - 1) };
            ui.set_current_step(cur);
            let view_key = (gen_key, cur, mask, vel_key, note_key);
            if c.view_key != Some(view_key) {
                let v = view::build(&gen_key, &c.pattern, cur);
                push_view(&ui, &v, &update_links);
                let rows = track_rows(p, &c.pattern, &gen_key, cur);
                ui.set_tracks(ModelRc::new(VecModel::from(rows)));
                c.view_key = Some(view_key);
            }
        };
        let factory = move || {
            let ui = AppWindow::new()?;
            Ok(ui)
        };
        // The window never changes size: the editor reports a fixed 860x768 logical size.
        if self.params.logging.value() {
            log_line("editor spawn: opening parented Slint/baseview window");
        }
        let resize_context = context.clone();
        let window = SlintWindow::open_parented(&parent, options, factory, setup, update, move |_, _| {
            // The plugin-initiated resize already happened locally; ask the host for the matching
            // view rect so the window and its content keep the same size.
            let _ = resize_context.request_resize();
        });
        if self.params.logging.value() {
            log_line("editor spawn: open_parented returned");
        }
        Box::new(SlintEditorHandle {
            window,
            params: self.params.clone(),
            shared: self.shared.clone(),
            scale: self.scale.clone(),
            midi_dir,
            folder_touched,
            migrated_from,
        })
    }
    fn size(&self) -> (u32, u32) {
        editor_size_for(
            self.shared.lfo_enabled.load(Relaxed),
            self.shared.ui_scale_percent.load(Relaxed),
        )
    }
    fn set_scale_factor(&self, factor: f32) -> bool {
        self.scale.store(factor.to_bits(), Relaxed);
        // Editor scale is a user preference, not project state: persist it globally.
        let mut s = globals::load();
        s.scale = if factor > 0.0 { Some(factor) } else { None };
        globals::save(&s);
        true
    }
    /// Claim a host-stolen editing key only while a text field has focus; leave host shortcuts alone.
    fn on_virtual_key_from_host(&self, key_code: VirtualKeyCode, is_down: bool, modifiers: Modifiers) -> bool {
        if !self.shared.text_focus.load(Relaxed) { return false; }
        let Some(key) = keys::edit_key(key_code, modifiers) else { return false };
        if let Ok(mut queue) = self.shared.key_queue.lock() {
            // A held key repeats a few dozen times a second; the cap guards a stalled tick.
            if queue.len() < 64 { queue.push((key, is_down)); }
        }
        true
    }
    fn param_value_changed(&self, _id: &str, _normalized_value: f32) {}
    fn param_modulation_changed(&self, _id: &str, _modulation_offset: f32) {}
    fn param_values_changed(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        std::env::temp_dir().join(format!("nrum-seq-{tag}-{}-{nanos}", std::process::id()))
    }

    #[test]
    fn an_empty_export_folder_uses_the_per_user_default_without_pinning_it() {
        let default = globals::default_midi_dir();
        assert_eq!(configured_midi_dir(None), (String::new(), None));
        assert_eq!(configured_midi_dir(Some("   ".into())), (String::new(), None));
        assert_eq!(export_folder(""), default);
        assert_eq!(export_folder("\t "), default);
        // A blank field must stay absent from the settings file instead of pinning the default.
        let p = DrumParams::default();
        let dir = Mutex::new(String::new());
        assert_eq!(global_settings(&p, &Shared::default(), 1.0, &dir, true, None).midi_dir, None);
    }

    #[test]
    fn a_stored_export_folder_is_kept_verbatim() {
        let stored = r"C:\Users\user\Music\nrum seq".to_string();
        assert_eq!(configured_midi_dir(Some(stored.clone())), (stored.clone(), None));
        assert_eq!(export_folder(&stored), PathBuf::from(&stored));
        assert_eq!(configured_midi_dir(None), (String::new(), None));
        assert_eq!(configured_midi_dir(Some("   ".into())), (String::new(), None));
        // Whitespace around a real path is trimmed before it is stored or exported. The
        // expected value goes through the same separator normalisation as the code.
        let trimmed = normalize_folder_text("  /tmp/exports  ");
        assert_eq!(
            configured_midi_dir(Some("  /tmp/exports  ".into())),
            (trimmed.clone(), None)
        );
        assert_eq!(export_folder("  /tmp/exports  "), PathBuf::from(trimmed));
    }

    #[test]
    fn a_legacy_working_directory_is_not_kept_as_a_choice() {
        let cwd = std::env::current_dir().unwrap().display().to_string();
        assert_eq!(configured_midi_dir(Some(cwd.clone())), (String::new(), Some(cwd)));
    }

    #[test]
    fn folder_paths_accept_both_separator_styles() {
        // Windows stores one native separator no matter which one was pasted.
        assert_eq!(
            normalize_folder_for(" C:/Users/Administrator/Desktop/ ", true),
            r"C:\Users\Administrator\Desktop\"
        );
        assert_eq!(
            normalize_folder_for(r"C:\Users\Administrator\Desktop", true),
            r"C:\Users\Administrator\Desktop"
        );
        assert_eq!(
            normalize_folder_for(r"C:/Users\Administrator/Music", true),
            r"C:\Users\Administrator\Music"
        );
        assert_eq!(
            normalize_folder_for(r"C:\Users/Administrator\Music", true),
            r"C:\Users\Administrator\Music"
        );
        // Explorer's "Copy as path" adds quotes; pasting them must not create a folder named
        // `"C:\...`.
        assert_eq!(
            normalize_folder_for("\"C:\\Users\\Administrator\\Desktop\"", true),
            r"C:\Users\Administrator\Desktop"
        );
        assert_eq!(
            normalize_folder_for("'/home/user/Music'", false),
            "/home/user/Music"
        );
        // A backslash is a valid character in a Linux folder name, so only Windows rewrites it.
        assert_eq!(
            normalize_folder_for("/home/user/odd\\name", false),
            "/home/user/odd\\name"
        );
        assert_eq!(normalize_folder_for("", true), "");
    }

    #[test]
    #[cfg(windows)]
    fn a_forward_slash_windows_folder_uses_native_separators() {
        let folder = export_folder("C:/Users/Administrator/Desktop/");
        assert_eq!(folder, PathBuf::from(r"C:\Users\Administrator\Desktop\"));
        assert_eq!(
            configured_midi_dir(Some("C:/Users/Administrator/Desktop/".into())),
            (r"C:\Users\Administrator\Desktop\".to_string(), None)
        );
    }

    #[test]
    fn a_tilde_folder_expands_to_the_home_directory() {
        let Some(home) = globals::user_home() else { return; };
        assert_eq!(export_folder("~/Music"), home.join("Music"));
        assert_eq!(export_folder("~"), home);
    }

    #[test]
    fn an_untouched_editor_keeps_a_folder_set_by_another_instance() {
        assert_eq!(
            midi_dir_to_save(false, String::new(), Some(r"D:\Exports".into()), None),
            Some(r"D:\Exports".into())
        );
        assert_eq!(
            midi_dir_to_save(false, r"C:\Mine".into(), Some(r"D:\Exports".into()), None),
            Some(r"D:\Exports".into())
        );
        assert_eq!(
            midi_dir_to_save(true, String::new(), Some(r"D:\Exports".into()), None),
            None
        );
        assert_eq!(
            midi_dir_to_save(true, r"C:\Mine".into(), Some(r"D:\Exports".into()), None),
            Some(r"C:\Mine".into())
        );
        assert_eq!(
            midi_dir_to_save(false, String::new(), Some("legacy".into()), Some("legacy")),
            None
        );
        assert_eq!(
            midi_dir_to_save(false, String::new(), Some(r"D:\Exports".into()), Some("legacy")),
            Some(r"D:\Exports".into())
        );
        assert_eq!(midi_dir_to_save(false, String::new(), None, Some("legacy")), None);
    }

    #[test]
    fn export_uses_the_configured_folder_when_writable() {
        let root = temp_root("writable");
        let folder = root.join("exports");
        let (path, used_fallback) = write_with_fallback(
            &folder,
            &root.join("default"),
            &root.join("temp"),
            "take.mid",
            b"MThd",
        )
        .expect("a writable folder must export");
        assert!(!used_fallback);
        assert_eq!(path, folder.join("take.mid"));
        assert_eq!(std::fs::read(&path).unwrap(), b"MThd");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn export_falls_back_to_the_per_user_default_when_the_configured_folder_is_unwritable() {
        let root = temp_root("blocked");
        std::fs::create_dir_all(&root).unwrap();
        let blocked = root.join("not-a-folder");
        std::fs::write(&blocked, b"occupied").unwrap();
        let fallback = root.join("default");
        let (path, used_fallback) =
            write_with_fallback(&blocked, &fallback, &root.join("temp"), "take.mid", b"MThd")
                .expect("a blocked folder must fall back");
        assert!(used_fallback);
        assert_eq!(path, fallback.join("take.mid"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn export_falls_back_when_the_configured_file_cannot_be_written() {
        let root = temp_root("file-collision");
        let configured = root.join("exports");
        std::fs::create_dir_all(configured.join("take.mid")).unwrap();
        let fallback = root.join("default");
        let (path, used_fallback) =
            write_with_fallback(&configured, &fallback, &root.join("temp"), "take.mid", b"MThd")
                .expect("a name collision must fall back");
        assert!(used_fallback);
        assert_eq!(path, fallback.join("take.mid"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn export_falls_back_to_temp_when_the_per_user_default_also_fails() {
        let root = temp_root("temp-tier");
        std::fs::create_dir_all(&root).unwrap();
        let configured = root.join("blocked");
        let fallback = root.join("also-blocked");
        std::fs::write(&configured, b"occupied").unwrap();
        std::fs::write(&fallback, b"occupied").unwrap();
        let temp = root.join("temp");
        let (path, used_fallback) =
            write_with_fallback(&configured, &fallback, &temp, "take.mid", b"MThd")
                .expect("the temp folder must accept the file");
        assert!(used_fallback);
        assert_eq!(path, temp.join("take.mid"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn built_in_presets_are_valid_for_the_current_bounds() {
        assert!(!PRESETS.is_empty());
        for preset in PRESETS {
            assert!(!preset.name.is_empty());
            assert!(preset.steps >= 1.0 && preset.steps <= MAX_STEPS as f32, "{}", preset.name);
            assert!(preset.pulses >= 0 && preset.pulses <= preset.steps as i32, "{}", preset.name);
            assert!((0.0..=1.0).contains(&preset.density), "{}", preset.name);
            assert!((0.0..=1.0).contains(&preset.probability), "{}", preset.name);
            assert!((0.0..=1.0).contains(&preset.seed), "{}", preset.name);
        }
    }

    #[test]
    fn edit_history_undoes_and_redoes_in_order() {
        use crate::edits::EditCell;
        let state = |hit: u8| crate::edits::EditState {
            version: 1,
            cells: vec![EditCell {
                lane: 0, step: 3, hit, accent: 0, probability: 255, ratchet: 1, offset: 0, length: 0,
            }],
        };
        let mut history = EditHistory::default();
        let first = state(1);
        let second = state(2);
        history.record(first.clone());
        history.record(second.clone());
        let current = state(0);
        assert_eq!(history.undo(current.clone()).unwrap().cells[0].hit, 2);
        assert_eq!(history.undo(second.clone()).unwrap().cells[0].hit, 1);
        assert_eq!(history.redo(first.clone()).unwrap().cells[0].hit, 2);
        assert_eq!(history.redo(second).unwrap().cells[0].hit, 0);
    }

    #[test]
    fn edit_history_does_not_duplicate_an_unchanged_snapshot() {
        use crate::edits::EditCell;
        let state = crate::edits::EditState {
            version: 1,
            cells: vec![EditCell {
                lane: 1, step: 2, hit: 1, accent: 0, probability: 255, ratchet: 1, offset: 0, length: 0,
            }],
        };
        let mut history = EditHistory::default();
        history.record(state.clone());
        history.record(state);
        assert_eq!(history.undo.len(), 1);
    }

    #[test]
    fn track_mask_covers_eight_lanes() {
        let p = DrumParams::default();
        assert_eq!(enabled_mask(&p) & 0b0000_0111, 0b0000_0111);
    }

    #[test]
    fn matrix_cells_follow_the_generated_pattern_length() {
        let p = DrumParams::default();
        for kind in Mode::all() {
            for steps in [1usize, 16, 64, 96, 128, 256, 1024] {
                let gen_key = GenParams {
                    kind, steps, pulses: 5.min(steps), density: 0.65, probability: 1.0,
                    ..GenParams::default()
                };
                let pattern = crate::sequence::generate(&gen_key);
                let rows = track_rows(&p, &pattern, &gen_key, 0);
                for row in &rows {
                    assert_eq!(
                        row.cells.row_count(),
                        pattern.steps,
                        "{kind:?} at {steps} steps has {} matrix cells",
                        row.cells.row_count()
                    );
                    assert_eq!(row.note, p.track_note(row.index as usize) as i32,
                        "{kind:?} lane {} shows the wrong MIDI note", row.index);
                }
                // The playhead must reach the final cell instead of wrapping at a shorter
                // host-step value while the view still draws the long pattern.
                let last = pattern.steps - 1;
                let rows = track_rows(&p, &pattern, &gen_key, last as i32);
                for row in &rows {
                    assert!(
                        row.cells.row_data(last).unwrap().playing,
                        "{kind:?} at {steps} steps cannot highlight the last cell"
                    );
                }
            }
        }
    }

    #[test]
    fn every_mode_sounds_past_six_bars_at_full_density() {
        let steps = 256usize;
        for kind in Mode::all() {
            let pulses = if kind == Mode::Cellular { 15 } else { steps };
            let gen_key = GenParams {
                kind, steps, pulses, density: 1.0, probability: 1.0,
                ..GenParams::default()
            };
            let pattern = crate::sequence::generate(&gen_key);
            assert!(
                (96..steps).any(|step| (0..TRACKS).any(|lane| pattern.hit[lane][step])),
                "{kind:?} is silent after bar 6 at full density"
            );
        }
    }

    #[test]
    fn matrix_gate_offset_is_read_per_lane() {
        let p = DrumParams::default();
        p.edit_overlay.set_offset(3, 5, 64);
        let gen_key = p.gen_params_at(LfoClock::default());
        let pattern = crate::sequence::generate(&gen_key);
        let rows = track_rows(&p, &pattern, &gen_key, 0);
        assert_eq!(rows[3].cells.row_data(5).unwrap().offset, 64);
        assert_eq!(rows[0].cells.row_data(5).unwrap().offset, 0);
    }

    #[test]
    fn modulation_hit_test_prefers_the_newest_overlapping_control() {
        let rects = [
            ModRect { target: 0, x: 0.0, y: 0.0, w: 100.0, h: 20.0, seq: 1 },
            ModRect { target: 3, x: 0.0, y: 0.0, w: 100.0, h: 20.0, seq: 2 },
        ];
        assert_eq!(mod_target_at(&rects, 50.0, 10.0), Some(3));
        assert_eq!(mod_target_at(&rects, 150.0, 10.0), None);
    }

    #[test]
    fn matrix_rows_follow_links_and_show_modulated_values() {
        let p = DrumParams {
            lfo1_links: std::sync::atomic::AtomicU64::new(crate::modulation::target_bit(ModTarget::Steps)),
            lfo1_wave: EnumParam::new("LFO 1 Wave", OscWave::Sine),
            lfo1_rate_mode: EnumParam::new("LFO 1 Rate Mode", LfoRateMode::Hz),
            lfo1_freq: FloatParam::new("LFO 1 Frequency", 0.5, FloatRange::Skewed { min: 0.01, max: LFO_MAX_HZ, factor: 0.25 }),
            lfo1_depth: FloatParam::new("LFO 1 Depth", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
            ..DrumParams::default()
        };
        let rows = matrix_rows(&p, LfoClock { beat: 0.5, seconds: 0.5 }, true);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].target.as_str(), "Steps");
        assert_eq!(rows[0].target_id, ModTarget::Steps.index() as i32);
        assert_ne!(rows[0].value.as_str(), rows[0].base.as_str());
    }

    #[test]
    fn target_views_expose_base_and_modulated_positions() {
        let p = DrumParams {
            lfo1_links: std::sync::atomic::AtomicU64::new(crate::modulation::target_bit(ModTarget::Steps)),
            lfo1_wave: EnumParam::new("LFO 1 Wave", OscWave::Sine),
            lfo1_rate_mode: EnumParam::new("LFO 1 Rate Mode", LfoRateMode::Hz),
            lfo1_freq: FloatParam::new("LFO 1 Frequency", 0.5, FloatRange::Skewed { min: 0.01, max: LFO_MAX_HZ, factor: 0.25 }),
            lfo1_depth: FloatParam::new("LFO 1 Depth", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 }),
            ..DrumParams::default()
        };
        let views = target_views(&p, LfoClock { beat: 0.5, seconds: 0.5 }, true);
        let steps = &views[ModTarget::Steps.index()];
        assert!(steps.linked);
        assert!(steps.value01 > steps.base01);
        assert!(steps.lfo_text.as_str().contains("LFO1"));
        assert!(!views[ModTarget::Density.index()].linked);
    }

    #[test]
    fn target_views_point_the_depth_band_in_the_polarity_direction() {
        let params = |polarity| DrumParams {
            lfo1_links: std::sync::atomic::AtomicU64::new(crate::modulation::target_bit(
                ModTarget::Steps,
            )),
            lfo1_depth: FloatParam::new(
                "LFO 1 Depth",
                1.0,
                FloatRange::Linear { min: 0.0, max: crate::modulation::LFO_MAX_DEPTH },
            ),
            lfo1_polarity: EnumParam::new("LFO 1 Polarity", polarity),
            ..DrumParams::default()
        };
        let band = |polarity| {
            let views = target_views(&params(polarity), LfoClock::default(), true);
            let view = &views[ModTarget::Steps.index()];
            (view.depth_up, view.depth_down)
        };
        let (up, down) = band(LfoPolarity::Bipolar);
        assert!(up >= 1.0 && down >= 1.0, "bipolar {up}/{down}");
        let (up, down) = band(LfoPolarity::Unipolar);
        assert!(up >= 1.0 && down == 0.0, "unipolar {up}/{down}");
        let (up, down) = band(LfoPolarity::UnipolarNegative);
        assert!(up == 0.0 && down >= 1.0, "unipolar negative {up}/{down}");
    }

    #[test]
    fn nearest_link_finds_the_mark_and_ignores_empty_space() {
        let marks = [
            LinkMark { x: 50.0, y: 50.0, r: 3.0, lane: 2, step: 7, len: 1 },
            LinkMark { x: 55.0, y: 50.0, r: 3.0, lane: 4, step: 4, len: 4 },
            LinkMark { x: 100.0, y: 100.0, r: 3.0, lane: -1, step: 5, len: 1 },
        ];
        assert_eq!(nearest_link(&marks, 50.5, 50.5), (2, 7));
        assert_eq!(nearest_link(&marks, 55.0, 50.0), (4, 6), "a range answers at its centre");
        assert_eq!(nearest_link(&marks, 20.0, 20.0), (-1, -1));
        assert!(step_has_mark(&marks, 2, 7));
        assert!(step_has_mark(&marks, -1, 5), "a shared mark answers any lane");
        assert!(!step_has_mark(&marks, 2, 9), "a step with no mark stays inactive");
        assert!(!step_has_mark(&marks, 3, 7), "another lane's mark is not a match");
    }

    #[test]
    fn appwindow_maps_keyboard_shortcuts_and_tab_focus() {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, WindowAdapter};
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        struct TestPlatform { window: Rc<MinimalSoftwareWindow>, start: Instant }
        impl Platform for TestPlatform {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.window.clone())
            }
            fn duration_since_start(&self) -> Duration { self.start.elapsed() }
        }

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(TestPlatform {
            window: window.clone(),
            start: Instant::now(),
        }))
        .unwrap();
        window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));
        let ui = AppWindow::new().unwrap();
        let randomizes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = randomizes.clone();
        ui.on_randomize_pressed(move || {
            counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        });
        ui.show().unwrap();
        let mut buffer = vec![slint::Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });

        // The rail must stay on the window's left edge. Give it a full mode list and look for the
        // active phosphor tick inside the first 34 columns; a centred rail leaves this region empty.
        ui.set_mode_names(ModelRc::new(VecModel::from(
            Mode::variants().iter().map(|n| SharedString::from(*n)).collect::<Vec<_>>(),
        )));
        ui.set_rail_order(ModelRc::new(VecModel::from(
            Mode::display_order().iter().map(|mode| mode.to_index() as i32).collect::<Vec<_>>(),
        )));
        ui.set_mode(0);
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
        // Sample near the rail's left padding, away from the centred two-digit label. Font
        // fallback on CI changes glyph coverage at x=10; x=3 is always the active background.
        let rail_px = buffer[(8 * WIDTH + 3) as usize];
        assert!(
            rail_px.g > 180 && rail_px.b > 150,
            "mode rail is not at the left edge: pixel ({}, {}) is {:?}",
            3, 8, rail_px
        );
        // The rail is ordered by display groups: Oscillator is the second row, not the fifth.
        ui.set_mode(Mode::Oscillator.to_index() as i32);
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
        let second = buffer[(19 * WIDTH + 3) as usize];
        let host_fifth = buffer[(70 * WIDTH + 3) as usize];
        assert!(
            second.g > 180 && second.b > 150,
            "display-order rail did not light Oscillator's second tick: {:?}",
            second
        );
        assert!(
            host_fifth.g <= 180 || host_fifth.b <= 150,
            "display-order rail still lit the host-order fifth tick: {:?}",
            host_fifth
        );
        ui.set_mode(0);
        // Matrix columns follow the generated pattern, not the raw fractional Steps slider.
        ui.set_steps(96.5);
        ui.set_pattern_steps(97);
        assert_eq!(ui.get_cells(), 97, "matrix ignored the generated pattern length");
        ui.set_pattern_steps(16);
        ui.set_steps(16.0);

        let press = |text: slint::SharedString| {
            window
                .try_dispatch_event(slint::platform::WindowEvent::KeyPressed { text })
                .unwrap();
        };
        // Matrix cursor: arrows move it while the window scope owns focus, Enter applies the
        // active edit mode. The fixture needs a populated matrix first.
        {
            use nice_plug::params::InternalParamMut;
            let p = DrumParams::default();
            unsafe {
                p.steps._internal_set_plain_value(16.0);
                p.pulses._internal_set_plain_value(5);
                p.density._internal_set_plain_value(0.65);
            }
            let gen_key = p.gen_params_at(LfoClock::default());
            let pattern = crate::sequence::generate(&gen_key);
            let rows = track_rows(&p, &pattern, &gen_key, 0);
            ui.set_tracks(ModelRc::new(VecModel::from(rows)));
            let edits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let counted = edits.clone();
            ui.on_edit_step(move |_, _, _| {
                counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            });
            press(slint::platform::Key::RightArrow.into());
            press(slint::platform::Key::RightArrow.into());
            press(slint::platform::Key::DownArrow.into());
            assert_eq!(ui.get_cursor_step(), 2, "right arrows did not move the matrix cursor");
            assert_eq!(ui.get_cursor_lane(), 1, "down arrow did not move the matrix lane");
            press(slint::platform::Key::Return.into());
            assert_eq!(
                edits.load(std::sync::atomic::Ordering::Relaxed),
                1,
                "Enter did not apply the edit mode to the cursor cell"
            );
        }

        // A shortcut fires with nothing focused, and again after Tab moves focus into a control,
        // whose key handler rejects it so it bubbles to the enclosing focus scope.
        press("r".into());
        press(slint::platform::Key::Tab.into());
        assert!(
            !ui.global::<HoverTip>().get_text().is_empty(),
            "focus did not surface the focused control's hint in the status strip"
        );
        press("r".into());
        assert_eq!(
            randomizes.load(std::sync::atomic::Ordering::Relaxed),
            2,
            "the r shortcut did not survive Tab moving focus into a control"
        );

        press("s".into());
        assert!(ui.get_settings_open(), "s did not open settings");
        press(slint::platform::Key::Escape.into());
        assert!(!ui.get_settings_open(), "Escape did not close settings");

        // A closed drawer is parked off-window; it must also leave the tab order, or Tab walks
        // into its MIDI folder field and starts typing into a panel nobody can see.
        for _ in 0..120 {
            press(slint::platform::Key::Tab.into());
            assert!(
                !ui.get_text_focused(),
                "a closed Settings drawer must not take keyboard focus"
            );
        }

        // Signal x-ray: a plain hover (no button) must publish the matrix step. TouchArea::moved
        // only fires while dragging, so the panel watches has-hover and mouse-x instead.
        window
            .try_dispatch_event(slint::platform::WindowEvent::PointerMoved {
                position: slint::LogicalPosition::new(170.0, 440.0),
            })
            .unwrap();
        assert_eq!(ui.get_hover_lane(), 0, "hovering the first matrix row did not publish its lane");
        assert!(ui.get_hover_step() >= 0, "hovering the matrix did not publish a step");

        // The edit-mode picker is declared after the outside-click catcher, so a click on HIT
        // reaches the picker row instead of being swallowed by the catcher. The picker sits at
        // 0,0 with 292px width, 6px padding, two columns and 4px spacing: column 1 centre is
        // 217px and the first 28px row centres at 20px.
        ui.set_edit_mode(0);
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
        ui.set_edit_menu_open(true);
        ui.set_edit_menu_x(0.0);
        ui.set_edit_menu_y(0.0);
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
        let hit_cell = slint::LogicalPosition::new(217.0, 20.0);
        window
            .try_dispatch_event(slint::platform::WindowEvent::PointerPressed {
                position: hit_cell,
                button: slint::platform::PointerEventButton::Left,
            })
            .unwrap();
        window
            .try_dispatch_event(slint::platform::WindowEvent::PointerReleased {
                position: hit_cell,
                button: slint::platform::PointerEventButton::Left,
            })
            .unwrap();
        assert_eq!(
            ui.get_edit_mode(),
            1,
            "clicking HIT in the edit-mode picker did not select HIT: the outside-click catcher \
             is probably declared after the picker and swallowed the click"
        );
        assert!(!ui.get_edit_menu_open(), "selecting a mode did not close the edit-mode picker");
    }

    /// Render one cycle of the matrix to PPM frames so the README GIF can be regenerated.
    /// `cargo test --lib write_ui_frames -- --ignored`, then `magick -delay 6 -loop 0 *.ppm out.gif`.
    #[test]
    #[ignore = "writes an animation frame sequence"]
    fn write_ui_frames() {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, WindowAdapter};
        use std::io::Write as _;
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        struct TestPlatform { window: Rc<MinimalSoftwareWindow>, start: Instant }
        impl Platform for TestPlatform {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.window.clone())
            }
            fn duration_since_start(&self) -> Duration { self.start.elapsed() }
        }

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(TestPlatform { window: window.clone(), start: Instant::now() })).unwrap();
        window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));
        let ui = AppWindow::new().unwrap();

        use nice_plug::params::InternalParamMut;
        let p = DrumParams::default();
        unsafe {
            p.steps._internal_set_plain_value(16.0);
            p.pulses._internal_set_plain_value(5);
            p.density._internal_set_plain_value(0.65);
            p.velocity._internal_set_plain_value(0.85);
        }
        let gen_key = p.gen_params_at(LfoClock::default());
        let pattern = crate::sequence::generate(&gen_key);
        let steps = 16usize;

        ui.set_mode(p.mode.value() as i32);
        ui.set_mode_names(ModelRc::new(VecModel::from(
            Mode::variants().iter().map(|n| SharedString::from(*n)).collect::<Vec<_>>(),
        )));
        ui.set_rail_order(ModelRc::new(VecModel::from(
            Mode::display_order().iter().map(|mode| mode.to_index() as i32).collect::<Vec<_>>(),
        )));
        ui.set_preset_names(ModelRc::new(VecModel::from(
            PRESETS.iter().map(|preset| SharedString::from(preset.name)).collect::<Vec<_>>(),
        )));
        ui.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
        let colors = p.theme.value().colors();
        let palette = ui.global::<Theme>();
        palette.set_c1(rgb(colors[0])); palette.set_c2(rgb(colors[1])); palette.set_c3(rgb(colors[2]));
        palette.set_hi(rgb(colors[3])); palette.set_bg1(rgb(colors[4])); palette.set_bg2(rgb(colors[5])); palette.set_bg3(rgb(colors[6]));
        palette.set_surface(rgb(colors[7])); palette.set_control(rgb(colors[8])); palette.set_control_hover(rgb(colors[9]));
        palette.set_text(rgb(colors[10])); palette.set_text_muted(rgb(colors[11])); palette.set_border(rgb(colors[12]));
        palette.set_cell_off(rgb(colors[13])); palette.set_on_accent(rgb(colors[14]));
        ui.global::<FocusRing>().set_color(rgb(colors[3]));
        ui.set_theme_index(p.theme.value().to_index() as i32);
        ui.set_steps(steps as f32);
        ui.set_pattern_steps(steps as i32);
        ui.set_pulses(p.pulses.value() as f32);
        ui.set_density(p.density.value());
        ui.set_probability(p.probability.value());
        ui.set_velocity(p.velocity.value());
        ui.set_gate(p.gate.value());
        ui.set_seed(p.seed.value());
        ui.set_steps_per_beat(4);
        ui.set_steps_per_bar(16);
        ui.set_mode_math(SharedString::from(crate::help::math(&gen_key)));
        ui.show().unwrap();

        let dir = std::env::temp_dir().join("nrum-seq-frames");
        std::fs::create_dir_all(&dir).unwrap();
        let mut buffer = vec![slint::Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
        let frame_count = steps;
        for frame in 0..frame_count {
            let cur = (frame % steps) as i32;
            let view = view::build(&gen_key, &pattern, cur);
            push_view(&ui, &view, &Mutex::new(Vec::<LinkMark>::new()));
            let rows = track_rows(&p, &pattern, &gen_key, cur);
            ui.set_tracks(ModelRc::new(VecModel::from(rows)));
            ui.set_current_step(cur);
            slint::platform::update_timers_and_animations();
            window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
            let path = dir.join(format!("frame-{frame:03}.ppm"));
            let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
            write!(out, "P6\n{WIDTH} {HEIGHT}\n255\n").unwrap();
            for p in &buffer { out.write_all(&[p.r, p.g, p.b]).unwrap(); }
        }
        println!("wrote {} frames to {}", frame_count, dir.display());
    }

    /// Parameters chosen so each generator's panel shows the structure it is named for.
    fn gif_params(kind: Mode) -> GenParams {
        let (steps, pulses, density, phase, ca_rule, symmetry, osc_wave, osc_rate, seed) = match kind {
            Mode::Euclidean => (16, 5, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Oscillator => (16, 8, 0.65, 0.0, 30, 4, 2, 2.0, 0.271),
            Mode::RaisedCosine => (16, 8, 0.65, 0.25, 30, 4, 0, 2.0, 0.271),
            Mode::Slowcat => (32, 5, 0.80, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::ToussaintDistance => (16, 5, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::WellFormed => (16, 5, 1.0, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::LSystem => (64, 10, 0.70, 0.0, 30, 1, 0, 2.0, 0.271),
            Mode::PhaseShift => (32, 7, 0.80, 0.25, 30, 4, 0, 2.0, 0.271),
            Mode::Polyrhythm => (16, 8, 0.80, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Syncopation => (16, 6, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::EuclideanSwing => (16, 5, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Markov => (16, 8, 0.70, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Bernoulli => (32, 5, 0.50, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Genetic => (16, 5, 0.50, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Brownian => (64, 5, 0.30, 0.2, 30, 4, 0, 2.0, 0.271),
            Mode::LevyFlight => (64, 5, 0.30, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Logistic => (32, 8, 0.70, 0.0, 30, 4, 0, 2.0, 0.30),
            Mode::PebbleBox => (32, 6, 0.75, 0.0, 128, 4, 0, 2.0, 0.271),
            Mode::Kuramoto => (64, 8, 0.80, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::ReactionDiffusion => (64, 5, 0.60, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Lorenz => (64, 5, 0.80, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Arnold => (16, 5, 0.60, 0.2, 30, 4, 0, 2.0, 0.271),
            Mode::TentMap => (64, 5, 0.70, 0.0, 30, 4, 0, 2.0, 0.20),
            Mode::HenonMap => (64, 5, 0.70, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Cantor => (81, 5, 1.0, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Cellular => (32, 8, 0.50, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Life => (64, 8, 0.65, 0.0, 0, 4, 0, 2.0, 0.271),
            Mode::Eulerian => (16, 2, 0.70, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Phyllotaxis => (32, 8, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Crystallographic => (16, 6, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Hilbert => (16, 3, 0.70, 0.25, 30, 4, 0, 2.0, 0.271),
            Mode::Ulam => (64, 8, 0.60, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Sieve => (32, 2, 0.70, 0.0, 60, 4, 0, 2.0, 0.271),
            Mode::Fibonacci => (64, 5, 0.65, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::Sturmian => (64, 5, 1.0, 0.5, 30, 4, 0, 2.0, 0.271),
            Mode::Vuza => (32, 5, 0.50, 0.0, 16, 4, 0, 2.0, 0.271),
            Mode::ThueMorse => (64, 12, 0.70, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::RudinShapiro => (64, 12, 0.70, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::AfricanBell => (24, 5, 1.0, 0.0, 30, 4, 0, 2.0, 0.271),
            Mode::PhaseCanon => (32, 5, 0.80, 0.0, 30, 4, 0, 2.0, 0.271),
        };
        GenParams {
            kind, steps, length: steps as f32, pulses, density, phase,
            ca_rule, symmetry, osc_wave, osc_rate, seed,
            ..GenParams::default()
        }
    }

    /// Render the amber mode tour for `assets/nrum-seq.gif`.
    #[test]
    #[ignore = "writes the mode-tour frames"]
    fn write_mode_gif_frames() {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, WindowAdapter};
        use std::io::Write as _;
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        struct TestPlatform { window: Rc<MinimalSoftwareWindow>, start: Instant }
        impl Platform for TestPlatform {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.window.clone())
            }
            fn duration_since_start(&self) -> Duration { self.start.elapsed() }
        }

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(TestPlatform { window: window.clone(), start: Instant::now() })).unwrap();
        window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));
        let ui = AppWindow::new().unwrap();
        let p = DrumParams::default();
        ui.set_mode_names(ModelRc::new(VecModel::from(
            Mode::variants().iter().map(|n| SharedString::from(*n)).collect::<Vec<_>>(),
        )));
        ui.set_rail_order(ModelRc::new(VecModel::from(
            Mode::display_order().iter().map(|mode| mode.to_index() as i32).collect::<Vec<_>>(),
        )));
        ui.set_wave_names(ModelRc::new(VecModel::from(
            OscWave::variants().iter().map(|name| SharedString::from(*name)).collect::<Vec<_>>(),
        )));
        ui.set_wave_paths(ModelRc::new(VecModel::from(
            view::wave_icon_paths().into_iter().map(SharedString::from).collect::<Vec<_>>(),
        )));
        ui.set_preset_names(ModelRc::new(VecModel::from(
            PRESETS.iter().map(|preset| SharedString::from(preset.name)).collect::<Vec<_>>(),
        )));
        ui.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
        let colors = crate::Theme::Amber.colors();
        let palette = ui.global::<Theme>();
        palette.set_c1(rgb(colors[0])); palette.set_c2(rgb(colors[1])); palette.set_c3(rgb(colors[2]));
        palette.set_hi(rgb(colors[3])); palette.set_bg1(rgb(colors[4])); palette.set_bg2(rgb(colors[5])); palette.set_bg3(rgb(colors[6]));
        palette.set_surface(rgb(colors[7])); palette.set_control(rgb(colors[8])); palette.set_control_hover(rgb(colors[9]));
        palette.set_text(rgb(colors[10])); palette.set_text_muted(rgb(colors[11])); palette.set_border(rgb(colors[12]));
        palette.set_cell_off(rgb(colors[13])); palette.set_on_accent(rgb(colors[14]));
        ui.global::<FocusRing>().set_color(rgb(colors[3]));
        ui.set_theme_index(crate::Theme::Amber.to_index() as i32);
        ui.set_steps_per_beat(4);
        ui.set_steps_per_bar(16);
        ui.show().unwrap();

        let dir = std::env::temp_dir().join("nrum-seq-gif");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut buffer = vec![slint::Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
        let mut frame = 0usize;
        let links = Mutex::new(Vec::<LinkMark>::new());
        for kind in Mode::display_order() {
            let g = gif_params(kind);
            let pattern = crate::sequence::generate(&g);
            let n = g.steps;
            ui.set_mode(kind.to_index() as i32);
            ui.set_steps(n as f32);
            ui.set_pattern_steps(n as i32);
            ui.set_pulses(g.pulses as f32);
            ui.set_density(g.density);
            ui.set_probability(g.probability);
            ui.set_velocity(g.velocity);
            ui.set_gate(p.gate.value());
            ui.set_seed(g.seed);
            ui.set_phase(g.phase);
            ui.set_osc_rate(g.osc_rate);
            ui.set_osc_wave(g.osc_wave as i32);
            ui.set_ca_rule(g.ca_rule as f32);
            ui.set_symmetry(g.symmetry as f32);
            ui.set_mode_math(SharedString::from(crate::help::math(&g)));
            for cur in [0usize, n / 2] {
                let cur = cur.min(n - 1) as i32;
                ui.set_current_step(cur);
                push_view(&ui, &view::build(&g, &pattern, cur), &links);
                ui.set_tracks(ModelRc::new(VecModel::from(track_rows(&p, &pattern, &g, cur))));
                slint::platform::update_timers_and_animations();
                window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
                let path = dir.join(format!("frame-{frame:03}.ppm"));
                let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
                write!(out, "P6\n{WIDTH} {HEIGHT}\n255\n").unwrap();
                for px in &buffer { out.write_all(&[px.r, px.g, px.b]).unwrap(); }
                frame += 1;
            }
        }
        println!("wrote {frame} frames to {}", dir.display());
    }

    /// Render one frame per mode plus a long-pattern frame. Ignored: developer contact sheet.
    #[test]
    #[ignore = "writes the all-mode contact sheet"]
    fn write_mode_sheet() {
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, WindowAdapter};
        use std::io::Write as _;
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        struct TestPlatform { window: Rc<MinimalSoftwareWindow>, start: Instant }
        impl Platform for TestPlatform {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.window.clone())
            }
            fn duration_since_start(&self) -> Duration { self.start.elapsed() }
        }

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(TestPlatform { window: window.clone(), start: Instant::now() })).unwrap();
        window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));
        let ui = AppWindow::new().unwrap();
        let p = DrumParams::default();
        ui.set_mode_names(ModelRc::new(VecModel::from(
            Mode::variants().iter().map(|n| SharedString::from(*n)).collect::<Vec<_>>(),
        )));
        ui.set_rail_order(ModelRc::new(VecModel::from(
            Mode::display_order().iter().map(|mode| mode.to_index() as i32).collect::<Vec<_>>(),
        )));
        ui.set_wave_names(ModelRc::new(VecModel::from(
            OscWave::variants().iter().map(|name| SharedString::from(*name)).collect::<Vec<_>>(),
        )));
        ui.set_wave_paths(ModelRc::new(VecModel::from(
            view::wave_icon_paths().into_iter().map(SharedString::from).collect::<Vec<_>>(),
        )));
        ui.set_preset_names(ModelRc::new(VecModel::from(
            PRESETS.iter().map(|preset| SharedString::from(preset.name)).collect::<Vec<_>>(),
        )));
        ui.set_version(SharedString::from(env!("CARGO_PKG_VERSION")));
        let colors = p.theme.value().colors();
        let palette = ui.global::<Theme>();
        palette.set_c1(rgb(colors[0])); palette.set_c2(rgb(colors[1])); palette.set_c3(rgb(colors[2]));
        palette.set_hi(rgb(colors[3])); palette.set_bg1(rgb(colors[4])); palette.set_bg2(rgb(colors[5])); palette.set_bg3(rgb(colors[6]));
        palette.set_surface(rgb(colors[7])); palette.set_control(rgb(colors[8])); palette.set_control_hover(rgb(colors[9]));
        palette.set_text(rgb(colors[10])); palette.set_text_muted(rgb(colors[11])); palette.set_border(rgb(colors[12]));
        palette.set_cell_off(rgb(colors[13])); palette.set_on_accent(rgb(colors[14]));
        ui.global::<FocusRing>().set_color(rgb(colors[3]));
        ui.set_theme_index(p.theme.value().to_index() as i32);
        ui.set_steps_per_beat(4);
        ui.set_steps_per_bar(16);
        ui.show().unwrap();

        let dir = std::env::temp_dir().join("nrum-seq-modes");
        std::fs::create_dir_all(&dir).unwrap();
        let mut buffer = vec![slint::Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
        let write_frame = |name: &str, buffer: &[slint::Rgb8Pixel]| {
            let path = dir.join(name);
            let mut out = std::io::BufWriter::new(std::fs::File::create(&path).unwrap());
            write!(out, "P6\n{WIDTH} {HEIGHT}\n255\n").unwrap();
            for pixel in buffer { out.write_all(&[pixel.r, pixel.g, pixel.b]).unwrap(); }
        };
        let links = Mutex::new(Vec::<LinkMark>::new());
        let steps = 64usize;
        ui.set_steps(steps as f32);
        ui.set_pattern_steps(steps as i32);
        for kind in Mode::all() {
            let gen_key = GenParams {
                kind, steps, pulses: 5.min(steps), density: 0.65, probability: 1.0,
                ..GenParams::default()
            };
            let pattern = crate::sequence::generate(&gen_key);
            ui.set_mode(kind.to_index() as i32);
            ui.set_current_step(0);
            ui.set_mode_math(SharedString::from(crate::help::math(&gen_key)));
            let view = view::build(&gen_key, &pattern, 0);
            push_view(&ui, &view, &links);
            ui.set_tracks(ModelRc::new(VecModel::from(track_rows(&p, &pattern, &gen_key, 0))));
            slint::platform::update_timers_and_animations();
            window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
            write_frame(&format!("mode-{:02}.ppm", kind.to_index()), &buffer);
        }

        // Long pattern: follow the last step so the custom scrollbar sits at its right edge.
        let steps = 256usize;
        let gen_key = GenParams {
            kind: Mode::Euclidean, steps, pulses: 16, density: 0.8, probability: 1.0,
            ..GenParams::default()
        };
        let pattern = crate::sequence::generate(&gen_key);
        ui.set_mode(Mode::Euclidean.to_index() as i32);
        ui.set_steps(steps as f32);
        ui.set_pattern_steps(steps as i32);
        ui.set_mode_math(SharedString::from(crate::help::math(&gen_key)));
        ui.set_current_step(0);
        push_view(&ui, &view::build(&gen_key, &pattern, 0), &links);
        ui.set_tracks(ModelRc::new(VecModel::from(track_rows(&p, &pattern, &gen_key, 0))));
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
        ui.set_current_step(steps as i32 - 1);
        push_view(&ui, &view::build(&gen_key, &pattern, steps as i32 - 1), &links);
        ui.set_tracks(ModelRc::new(VecModel::from(track_rows(&p, &pattern, &gen_key, steps as i32 - 1))));
        slint::platform::update_timers_and_animations();
        window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
        write_frame("long-256.ppm", &buffer);
        println!("wrote mode sheet and long frame to {}", dir.display());
    }

    /// Measure matrix model + first-layout cost at increasing step counts. Ignored: this is a
    /// developer probe, not an assertion.
    #[test]
    #[ignore = "prints matrix timing"]
    fn measure_matrix_cost() {
        use nice_plug::params::InternalParamMut;
        use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
        use slint::platform::{Platform, WindowAdapter};
        use std::rc::Rc;
        use std::time::{Duration, Instant};

        struct TestPlatform { window: Rc<MinimalSoftwareWindow>, start: Instant }
        impl Platform for TestPlatform {
            fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
                Ok(self.window.clone())
            }
            fn duration_since_start(&self) -> Duration { self.start.elapsed() }
        }

        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        slint::platform::set_platform(Box::new(TestPlatform { window: window.clone(), start: Instant::now() })).unwrap();
        window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));
        let ui = AppWindow::new().unwrap();
        ui.show().unwrap();
        let p = DrumParams::default();
        let mut buffer = vec![slint::Rgb8Pixel::new(0, 0, 0); (WIDTH * HEIGHT) as usize];
        for steps in [64usize, 256, 512, 1024] {
            unsafe { p.steps._internal_set_plain_value(steps as f32); }
            let gen_key = p.gen_params_at(LfoClock::default());
            let pattern = crate::sequence::generate(&gen_key);
            let t0 = Instant::now();
            let rows = track_rows(&p, &pattern, &gen_key, 0);
            let build = t0.elapsed();
            ui.set_tracks(ModelRc::new(VecModel::from(rows)));
            ui.set_steps(steps as f32);
            ui.set_pattern_steps(steps as i32);
            ui.set_steps_per_beat(4);
            ui.set_steps_per_bar(16);
            let t1 = Instant::now();
            slint::platform::update_timers_and_animations();
            window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
            let layout = t1.elapsed();
            window.request_redraw();
            let t2 = Instant::now();
            window.draw_if_needed(|renderer| { renderer.render(&mut buffer, WIDTH as usize); });
            let paint = t2.elapsed();
            println!("steps {steps:4}: rows {:8.2?}  layout+first paint {:8.2?}  repaint {:8.2?}", build, layout, paint);
        }
    }

    #[test]
    fn editor_size_scales_and_makes_room_for_lfo() {
        assert_eq!(editor_size_for(false, 100), (860, 768));
        assert_eq!(editor_size_for(true, 100), (860, 862));
        assert_eq!(editor_size_for(false, 80), (688, 614));
        assert_eq!(editor_size_for(true, 60), (516, 517));
        // 120% is no longer offered; helper input clamps to the 100% maximum.
        assert_eq!(editor_size_for(false, 120), (860, 768));
    }

    #[test]
    fn mode_rows_fill_three_columns_and_keep_every_host_index() {
        let rows = mode_rows();
        assert!(rows[0].header, "the first row must be a group header");
        let mut indices = Vec::new();
        for row in &rows {
            if row.header {
                assert_eq!((row.left, row.middle, row.right), (-1, -1, -1));
                assert!(!row.has_middle && !row.has_right);
                continue;
            }
            assert!(row.left >= 0);
            indices.push(row.left);
            if row.has_middle {
                assert!(row.middle >= 0);
                indices.push(row.middle);
            } else {
                assert_eq!(row.middle, -1, "a short row must not name a middle mode");
            }
            if row.has_right {
                assert!(row.right >= 0);
                indices.push(row.right);
            } else {
                assert_eq!(row.right, -1, "a short row must not name a right mode");
            }
        }
        indices.sort_unstable();
        assert_eq!(indices, (0..<Mode as Enum>::variants().len() as i32).collect::<Vec<_>>());
        assert!(mode_menu_height(&rows) <= HEIGHT as f32, "the 3-column menu must fit the window");
    }

    /// `ui/shared.slint` is duplicated verbatim in nrum seq and nelody seq. Editing it must be a
    /// deliberate act: change it, copy it to the sibling repository, then update both hashes.
    #[test]
    fn the_shared_ui_matches_its_pinned_hash() {
        let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/ui/shared.slint"))
            .expect("ui/shared.slint is missing");
        let mut hash = 0xcbf29ce484222325u64;
        for byte in text.bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
        assert_eq!(
            hash, 0x2f6b25140f8f9105,
            "ui/shared.slint changed: copy it to the sibling repository and update both pins"
        );
    }
}
