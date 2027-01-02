//! Track render loop and block dispatch.

use super::events::*;
use super::phonemes::*;
use super::playback::*;
use super::*;

/// Pitch-dependent harmonic-frequency tilt smoothing state. The returned
/// smoothing value is fed into the per-block harmonic boost stage.
#[derive(Debug, Clone)]
pub(crate) struct PitchTiltState {
    pub(crate) pitch_ref: f32,
    pub(crate) cur_s: f32,
    pub(crate) delta: f32,
    pub(crate) old: f32,
    pub(crate) counter: i32,
}

impl Default for PitchTiltState {
    fn default() -> Self {
        Self {
            pitch_ref: f32::from_bits(0xff7f_ffff),
            cur_s: -1.0,
            delta: 0.0,
            old: -1.0,
            counter: -1,
        }
    }
}

impl PitchTiltState {
    fn step(&mut self, pitch_a: f32, s_base: f32, diff_pitch: f32, gate: bool) -> f32 {
        let mut s_new = s_base;
        if !gate {
            let d = s_new - 0.5f32;
            return if s_new < 0.0 || s_new > 0.5 {
                -4.0f32 * d * d
            } else {
                4.0f32 * d * d
            };
        }
        if self.cur_s < 0.0 {
            self.cur_s = s_base;
        }
        if diff_pitch > 0.0 {
            let b = (diff_pitch * 0.0001953125f32).min(0.15625f32);
            s_new += b;
            if s_new > 1.0 {
                s_new = 1.0;
            }
        }
        if pitch_a != self.pitch_ref {
            self.old = self.cur_s;
            self.delta = s_new - self.cur_s;
            self.pitch_ref = pitch_a;
            self.counter = 0;
        }
        if self.counter >= 0 && self.counter < 30 {
            let t = self.counter as f32 / 30.0f32;
            let base = self.old + self.delta * t;
            s_new = base + t * (s_new - base);
            self.counter += 1;
        }
        self.cur_s = s_new;
        let d = s_new - 0.5f32;
        if s_new < 0.0 || s_new > 0.5 {
            -4.0f32 * d * d
        } else {
            4.0f32 * d * d
        }
    }
}

/// Gate for the voice path: the primary channel has the voice flag set and
/// a finite pitch, and the secondary channel entry exists with a count
/// greater than two.
#[allow(dead_code)]
pub fn voice_gate_open(flags: u32, pitch: f32, chb_count: Option<i32>) -> bool {
    (flags & 0x200) != 0
        && pitch > -3.4028234663852886e38f32
        && chb_count.map(|c| c > 2).unwrap_or(false)
}

fn apply_sta_pitch_variants(bank: &DdiBank, events: &mut [EventSeg], pitch_curve: Option<&[f32]>) {
    // Stationary source-frame variants are selected from the actual pitch
    // curve at the last block of the stationary region.
    if let Some(pc) = pitch_curve {
        let n = events.len();
        let mut i = 0usize;
        while i < n {
            if events[i].seg.mode == SegMode::Sta {
                let key = events[i].seg.key.clone();
                let nsb = events[i].note_sb;
                let mut j = i + 1;
                while j < n
                    && events[j].seg.mode == SegMode::Sta
                    && events[j].seg.key == key
                    && events[j].note_sb == nsb
                    && events[j].start_blk == events[j - 1].end_blk
                {
                    j += 1;
                }
                let last_blk = events[j - 1].end_blk.saturating_sub(1) as usize;
                if let Some(pend) = pc.get(last_blk).copied().filter(|v| v.is_finite()) {
                    if let Some(tab) = find_table(bank, &key) {
                        let vsel = if crate::config::flag("V4_STA_FLOOR") {
                            tab.iter()
                                .filter(|v| v.pitch <= pend + 1e-4)
                                .max_by(|a, b| {
                                    a.pitch
                                        .partial_cmp(&b.pitch)
                                        .unwrap_or(std::cmp::Ordering::Equal)
                                })
                                .or_else(|| {
                                    tab.iter().min_by(|a, b| {
                                        a.pitch
                                            .partial_cmp(&b.pitch)
                                            .unwrap_or(std::cmp::Ordering::Equal)
                                    })
                                })
                        } else {
                            pick_nearest(tab, pend)
                        };
                        if let Some(v) = vsel {
                            for k in i..j {
                                events[k].var_pitch = v.pitch;
                            }
                        }
                    }
                }
                i = j;
            } else {
                i += 1;
            }
        }
    }
}

fn build_segment_block_map(events: &[EventSeg], total_blocks: usize) -> Vec<Option<usize>> {
    // Map block -> active segment index.
    let mut seg_at: Vec<Option<usize>> = vec![None; total_blocks + 8];
    let seg_first = crate::config::flag("V4_SEG_FIRST");
    let seg_sta = crate::config::flag("V4_SEG_STA");
    for (ei, ev) in events.iter().enumerate() {
        let lo = ev.start_blk.max(ev.clip_start);
        for b in lo..ev.end_blk.min(seg_at.len() as u32) {
            if seg_first {
                if seg_at[b as usize].is_none() {
                    seg_at[b as usize] = Some(ei);
                }
            } else if seg_sta {
                let keep = seg_at[b as usize]
                    .map(|pe| {
                        let pm = events[pe].seg.mode;
                        matches!(pm, SegMode::Sta | SegMode::Tail | SegMode::LeadCv)
                            && !matches!(ev.seg.mode, SegMode::Sta)
                    })
                    .unwrap_or(false);
                if !keep {
                    seg_at[b as usize] = Some(ei);
                }
            } else {
                seg_at[b as usize] = Some(ei);
            }
        }
    }
    seg_at
}

struct RecordCall {
    start: u32,
    note: NoteCtx,
    kind: u8,
}

fn collect_record_calls(
    bank: &DdiBank,
    caches: &mut Caches,
    events: &[EventSeg],
    seg_at: &[Option<usize>],
    pitch_curve: Option<&[f32]>,
) -> (Vec<RecordCall>, Vec<RecordCall>) {
    let mut record_calls: Vec<RecordCall> = Vec::new();
    let mut lead_calls: Vec<RecordCall> = Vec::new();
    let mut prev_mode: Option<SegMode> = None;
    let mut prev_sta: Option<(u32, String)> = None;
    let mut prev_t10_rec: Option<u32> = None;
    let mut dummy_x0 = 0.0f32;
    let mut dummy_x1 = 0.0f32;
    for ev in events.iter() {
        let is_stable_or_tail = matches!(ev.seg.mode, SegMode::Sta | SegMode::Tail);
        if is_stable_or_tail {
            let p_ev = pitch_curve
                .and_then(|c| c.get(ev.start_blk as usize).copied())
                .filter(|v| v.is_finite())
                .unwrap_or(ev.target);
            if let Some(pcur) = prep_block(
                bank,
                caches,
                ev,
                ev.start_blk,
                p_ev,
                &mut dummy_x0,
                true,
                None,
                0.0,
            ) {
                let tc = pcur.ctx;
                let split_len = if ev.start_blk > 0 {
                    seg_at[(ev.start_blk - 1) as usize].and_then(|pe| {
                        let pp = pitch_curve
                            .and_then(|c| c.get((ev.start_blk - 1) as usize).copied())
                            .filter(|v| v.is_finite())
                            .unwrap_or(events[pe].target);
                        prep_block(
                            bank,
                            caches,
                            &events[pe],
                            ev.start_blk - 1,
                            pp,
                            &mut dummy_x1,
                            true,
                            None,
                            0.0,
                        )
                        .map(|p| p.ctx)
                    })
                } else {
                    None
                }
                .unwrap_or_else(|| tc.clone());
                let (state_word, time_scale) = match ev.seg.mode {
                    SegMode::Sta => {
                        let key0 = ev.seg.key.first().cloned().unwrap_or_default();
                        let cont = prev_sta
                            .as_ref()
                            .map(|(end, k0)| *end == ev.start_blk && *k0 == key0)
                            .unwrap_or(false);
                        (if cont { 0x101u32 } else { 0x100u32 }, 0u32)
                    }
                    _ => {
                        let src0 = ev.seg.key.first().map(|x| x.as_str()).unwrap_or("");
                        let w = if prev_mode == Some(SegMode::Sta)
                            && prev_t10_rec == Some(phoneme_id(bank, src0))
                        {
                            0x1u32
                        } else {
                            0x0u32
                        };
                        (w, ev.split_len as u32)
                    }
                };
                let kind = if ev.seg.mode == SegMode::Sta {
                    1u8
                } else {
                    2u8
                };
                let src = ev.seg.key.first().map(|x| x.as_str()).unwrap_or("");
                let note_id = phoneme_id(bank, src);
                record_calls.push(RecordCall {
                    start: ev.start_blk,
                    kind,
                    note: NoteCtx {
                        template_a: split_len,
                        template_b: tc,
                        state_word,
                        note_id,
                        time_scale,
                    },
                });
            }
        } else {
            // Transition ART records (consonant to vowel, etc.) use the regular
            // call; pure vowel onsets from silence are skipped for isolated notes.
            let is_sil_onset = ev.seg.key.len() >= 2 && ev.seg.key[0] == "Sil";
            if !is_sil_onset {
                let p_ev = pitch_curve
                    .and_then(|c| c.get(ev.start_blk as usize).copied())
                    .filter(|v| v.is_finite())
                    .unwrap_or(ev.target);
                if let Some(pcur) = prep_block(
                    bank,
                    caches,
                    ev,
                    ev.start_blk,
                    p_ev,
                    &mut dummy_x0,
                    true,
                    None,
                    0.0,
                ) {
                    let tc = pcur.ctx;
                    let split_len = if ev.start_blk > 0 {
                        seg_at[(ev.start_blk - 1) as usize].and_then(|pe| {
                            let pp = pitch_curve
                                .and_then(|c| c.get((ev.start_blk - 1) as usize).copied())
                                .filter(|v| v.is_finite())
                                .unwrap_or(events[pe].target);
                            prep_block(
                                bank,
                                caches,
                                &events[pe],
                                ev.start_blk - 1,
                                pp,
                                &mut dummy_x1,
                                true,
                                None,
                                0.0,
                            )
                            .map(|p| p.ctx)
                        })
                    } else {
                        None
                    }
                    .unwrap_or_else(|| tc.clone());
                    let src = ev.seg.key.first().map(|x| x.as_str()).unwrap_or("");
                    let note_id = phoneme_id(bank, src);
                    let state_word =
                        if prev_mode == Some(SegMode::Sta) && prev_t10_rec == Some(note_id) {
                            1u32
                        } else {
                            0u32
                        };
                    lead_calls.push(RecordCall {
                        start: ev.start_blk,
                        kind: 3u8,
                        note: NoteCtx {
                            template_a: split_len,
                            template_b: tc,
                            state_word,
                            note_id,
                            time_scale: ev.split_len as u32,
                        },
                    });
                }
            }
        }
        if ev.seg.mode == SegMode::Sta {
            prev_sta = Some((ev.end_blk, ev.seg.key.first().cloned().unwrap_or_default()));
        } else {
            prev_sta = None;
        }
        prev_mode = Some(ev.seg.mode);
        prev_t10_rec = Some(phoneme_id(
            bank,
            ev.seg.key.first().map(|x| x.as_str()).unwrap_or(""),
        ));
    }
    record_calls.sort_by_key(|r| r.start);
    lead_calls.sort_by_key(|r| r.start);
    (record_calls, lead_calls)
}

fn call281_enabled(mode: &str, kind: u8) -> bool {
    match mode {
        "all" => true,
        "sta" => kind == 1,
        "tail" => kind == 2,
        "lead" => kind == 3,
        _ => false,
    }
}

fn build_pre_contexts(
    bank: &DdiBank,
    caches: &mut Caches,
    events: &[EventSeg],
    seg_at: &[Option<usize>],
    pitch_curve: Option<&[f32]>,
) -> (
    Vec<Option<crate::dse::context::CtxData>>,
    Vec<Option<crate::dse::context::CtxData>>,
) {
    // Pre-pass: compute the context after the template transition at each
    // block, used as the static phrase templates for all records (including
    // pre-roll).
    let mut pre_ctx: Vec<Option<crate::dse::context::CtxData>> = vec![None; seg_at.len()];
    let mut pre_ctx_sta: Vec<Option<crate::dse::context::CtxData>> = vec![None; seg_at.len()];
    {
        let mut pre_template_state = TemplateContextState::default();
        let mut prev_ev_pre: Option<usize> = None;
        let mut x_pre = 0.0f32;
        for blk in 0..seg_at.len() {
            if let Some(ei) = seg_at[blk] {
                let ev = &events[ei];
                let pblk = pitch_curve
                    .and_then(|c| c.get(blk).copied())
                    .filter(|v| v.is_finite())
                    .unwrap_or(ev.target);
                if let Some(p) = prep_block(
                    bank, caches, ev, blk as u32, pblk, &mut x_pre, true, None, 0.0,
                ) {
                    let mut c = p.ctx;
                    pre_ctx[blk] = Some(c.clone());
                    let is_sta = ev.seg.mode == SegMode::Sta;
                    let ev_start = blk as u32 == ev.start_blk;
                    let ph_id_of = |k: &[String]| -> i32 {
                        let s = k
                            .get(1)
                            .or_else(|| k.get(0))
                            .map(|x| x.as_str())
                            .unwrap_or("");
                        match phoneme_id(bank, s) {
                            0xffff_ffff => 0,
                            v => v as i32,
                        }
                    };
                    let prev_note_type: Option<i32> = if ev_start {
                        prev_ev_pre.map(|pe| {
                            let pev = &events[pe];
                            if pev.seg.mode == SegMode::Sta {
                                -1
                            } else {
                                ph_id_of(&pev.seg.key)
                            }
                        })
                    } else {
                        None
                    };
                    let note_type: i32 = if is_sta { -1 } else { ph_id_of(&ev.seg.key) };
                    if is_sta && pre_template_state.previous_template.rows_a.is_empty() {
                        pre_template_state.previous_template = c.clone();
                    }
                    apply_template_transition(
                        &mut pre_template_state,
                        &mut c,
                        None,
                        blk as u32,
                        note_type,
                        true,
                        ev.start_blk,
                        prev_note_type,
                    );
                    pre_ctx_sta[blk] = Some(c);
                    prev_ev_pre = Some(ei);
                }
            }
        }
    }
    (pre_ctx, pre_ctx_sta)
}

fn update_record_templates(
    record_calls: &mut [RecordCall],
    events: &[EventSeg],
    pre_ctx: &[Option<crate::dse::context::CtxData>],
    pre_ctx_sta: &[Option<crate::dse::context::CtxData>],
) {
    let sta_starts: Vec<u32> = events
        .iter()
        .filter(|e| e.seg.mode == SegMode::Sta)
        .map(|e| e.start_blk)
        .collect();
    for rc in record_calls.iter_mut() {
        let rs = rc.start as usize;
        if rc.kind == 1 {
            if rs > 0 {
                if let Some(tp) = pre_ctx_sta.get(rs - 1).and_then(|x| x.as_ref()) {
                    rc.note.template_a = tp.clone();
                }
            }
            if let Some(tc_) = pre_ctx_sta.get(rs).and_then(|x| x.as_ref()) {
                rc.note.template_b = tc_.clone();
            }
        } else {
            let lo = rc.start.saturating_sub(86);
            let sta_updated = sta_starts.iter().any(|&b| b >= lo && b < rc.start);
            let src_a = if sta_updated { &pre_ctx_sta } else { &pre_ctx };
            if rs > 0 {
                if let Some(tp) = src_a.get(rs - 1).and_then(|x| x.as_ref()) {
                    rc.note.template_a = tp.clone();
                }
            }
            if let Some(tc_) = pre_ctx.get(rs).and_then(|x| x.as_ref()) {
                rc.note.template_b = tc_.clone();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_track_blocks(
    bank: &DdiBank,
    caches: &mut Caches,
    events: &[EventSeg],
    seg_at: &[Option<usize>],
    pitch_curve: Option<&[f32]>,
    dyn_curve: Option<&[f32]>,
    vib_curve: Option<&[f32]>,
    g_curve: Option<&[f32]>,
    c_curve: Option<&[f32]>,
    r_curve: Option<&[f32]>,
    forced_clean_scale: bool,
    scale_curve: Option<&[f32]>,
    record_calls: &[RecordCall],
    interpolation_mode: &str,
    interpolation_enabled: bool,
    total_blocks: usize,
) -> Vec<f32> {
    let timbre = load_default_timbre();
    let mut timbre_state = TimbreState::default();
    let mut template_state = TemplateContextState::default();
    let mut eng = SynthBlockEngine::new(1.0, 2, 1025);
    let mut phase_state = PhaseStepState::default();
    let mut pipe = OutputPipeline::new(BLOCK, FFT_LEN, output_window_512());
    let mut samples: Vec<f32> = Vec::with_capacity((total_blocks + 8) * BLOCK);
    let mut smooth_state = RowSmoothState::default();
    let mut in_sta = false;
    let mut sta_e2: Option<crate::dse::context::CtxData> = None;
    let mut prev_ev: Option<usize> = None;
    let mut tilt17 = PitchTiltState::default();
    let mut prev_gate_acc = false;
    let mut residual_pending = false;
    let mut x_main = 0.0f32;
    let prev_env_tail = std::cell::Cell::new(f32::NAN);
    for blk in 0..seg_at.len() {
        let prev_gate_for_res = prev_gate_acc;
        let mut gate_cur_acc = false;
        let frame_opt = seg_at[blk].and_then(|ei| {
            let ev = &events[ei];
            let pblk = pitch_curve
                .and_then(|c| c.get(blk).copied())
                .filter(|v| v.is_finite())
                .unwrap_or(ev.target);
            let curve2 = dyn_curve
                .and_then(|c| c.get(blk).copied())
                .unwrap_or(0.5f32);
            let va5 = vib_curve
                .and_then(|c| c.get(blk).copied())
                .unwrap_or(0.0f32);
            let p = prep_block(
                bank,
                caches,
                ev,
                blk as u32,
                pblk,
                &mut x_main,
                false,
                prev_env_tail
                    .get()
                    .is_finite()
                    .then_some(prev_env_tail.get()),
                va5,
            )?;
            let BlockPrep {
                ctx: base_ctx,
                raw,
                fidx_sel,
                vfsrc_pitch,
                vfsrc_pitch2,
                vfsrc_base_pitch,
                ratio,
                gate,
                e12_pos,
                ch_a_shift,
            } = p;
            let gate_active = gate;
            gate_cur_acc = gate_active;
            let mut ctx = base_ctx;
            let vfsrc = find_table(bank, &ev.seg.key).expect("table");
            let vfsrc = fsrc_variant(vfsrc, ev, pblk).expect("variants");
            let is_sta = ev.seg.mode == SegMode::Sta;
            let ev_start = blk as u32 == ev.start_blk;
            let ph_id_of = |k: &[String]| -> i32 {
                let s = k
                    .get(1)
                    .or_else(|| k.get(0))
                    .map(|x| x.as_str())
                    .unwrap_or("");
                match phoneme_id(bank, s) {
                    0xffff_ffff => 0,
                    v => v as i32,
                }
            };
            let prev_note_type: Option<i32> = if ev_start {
                prev_ev.map(|pe| {
                    let pev = &events[pe];
                    if pev.seg.mode == SegMode::Sta {
                        -1
                    } else {
                        ph_id_of(&pev.seg.key)
                    }
                })
            } else {
                None
            };
            let note_type: i32 = if is_sta { -1 } else { ph_id_of(&ev.seg.key) };
            // Copy or update the phrase template (stationary note vs transition note).
            if is_sta && template_state.previous_template.rows_a.is_empty() {
                template_state.previous_template = ctx.clone();
            }
            apply_template_transition(
                &mut template_state,
                &mut ctx,
                None,
                blk as u32,
                note_type,
                true,
                ev.start_blk,
                prev_note_type,
            );
            // Interpolate the context toward templates for each subsequent f0 record.
            if interpolation_enabled {
                let split = record_calls
                    .iter()
                    .position(|r| r.start as usize > blk)
                    .unwrap_or(record_calls.len());
                for oi in (split..record_calls.len()).chain((0..split).rev()) {
                    let rc = &record_calls[oi];
                    if call281_enabled(interpolation_mode, rc.kind) {
                        let in_active_list = id_in_active_list(bank, rc.note.note_id);
                        let _ = interpolate_context_towards_templates(
                            &mut ctx,
                            &rc.note,
                            blk as u32,
                            rc.start,
                            22050.0f32,
                            0,
                            in_active_list,
                        );
                    }
                }
            }
            // Residual level decay for stationary notes and transition residuals.
            apply_row_smoothing(
                &mut smooth_state,
                &template_state,
                &mut ctx,
                blk as u32,
                note_type,
                true,
                ev.start_blk,
                ev.end_blk,
                prev_note_type,
                true,
            );
            // Accumulate raw source-frame deltas for stationary notes.
            if is_sta {
                if !in_sta {
                    in_sta = true;
                    sta_e2 = Some(raw.ctx.clone());
                } else if let Some(mut prev) = sta_e2.take() {
                    apply_frame_delta_correction(
                        &mut ctx,
                        &raw.ctx,
                        &mut prev,
                        blk as u32,
                        ev.start_blk,
                        true,
                        true,
                    );
                    sta_e2 = Some(raw.ctx.clone());
                }
            } else {
                in_sta = false;
                sta_e2 = None;
            }
            // Apply the timbre row response for the target pitch relative to the source pitch.
            {
                let e40 = [pblk, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
                let nt = TimbreNote {
                    start: ev.start_blk as i32,
                    end: ev.end_blk as i32,
                    first_id: 0,
                    second_id: note_type,
                    has_fsrc: true,
                    gate_lo: 0,
                    gate_hi: 0,
                };
                let fs = TimbreSource {
                    x_cents: vfsrc_pitch,
                    y_value: 0.6,
                };
                let _ = apply_note_timbre(
                    &timbre,
                    &mut timbre_state,
                    &mut ctx,
                    blk as u32,
                    &nt,
                    &fs,
                    &e40,
                    gate_active,
                    curve2,
                    false,
                );
            }
            prev_env_tail.set(ctx.env.points.last().map(|p| p.1).unwrap_or(f32::NAN));
            prev_ev = Some(ei);
            // f0 scaling is not applied on transitions: a transition ART record
            // keeps the blended raw/interp f0 without the factor.
            // Source PCM frame and prepared spectrum for the primary channel.
            let prep = caches.prepared(vfsrc.pcm_base, fidx_sel as u32);
            let prev_block_is_sta = if blk > 0 {
                seg_at
                    .get(blk - 1)
                    .and_then(|x| *x)
                    .map(|pi| events[pi].seg.mode == SegMode::Sta)
                    .unwrap_or(false)
            } else {
                false
            };
            let note_start = gate_active
                && ev_start
                && blk > 0
                && residual_pending
                && prev_gate_for_res
                && !(is_sta && prev_block_is_sta);
            let snapshot_after = gate_active && (blk as u32 + 1 == ev.end_blk);
            let ch_a = SynthBlockInput {
                flags: 0x8000_0000,
                pitch: raw.ctx.pitch,
                freqs: &raw.freqs,
                levels: &raw.levels,
                phases: &raw.phases,
                re: &prep.0,
                im: &prep.1,
                harmonic_count: raw.freqs.len(),
            };
            eng.k_gain = ratio;
            eng.stride = 2;
            eng.output_count = 1025;
            let gate = true;
            let diff_pitch = vfsrc_base_pitch - pblk;
            if gate_active {
                let g_val = g_curve.and_then(|c| c.get(blk).copied()).unwrap_or(0.5f32);
                let c_val = c_curve.and_then(|c| c.get(blk).copied()).unwrap_or(0.0f32);
                let r_val = r_curve.and_then(|c| c.get(blk).copied()).unwrap_or(0.5f32);
                eng.tilt_a = tilt17.step(vfsrc_pitch2, g_val, diff_pitch, gate);
                eng.boost_in = Some((vfsrc_pitch2, diff_pitch, gate, c_val, r_val));
            } else {
                eng.boost_in = None;
            }
            advance_phase_step(
                &mut phase_state,
                ctx.flags,
                ctx.pitch,
                if gate_active { 1 } else { 0 },
            );
            let (fr_re, fr_im) = if gate_active {
                // Scale `ctx.f0` by the f0 weight before synthesis.
                let r_val = r_curve.and_then(|c| c.get(blk).copied()).unwrap_or(0.5f32);
                let wf = eng
                    .f0_weight
                    .step(vfsrc_pitch2, vfsrc_base_pitch, pblk, r_val);
                ctx.f0 *= crate::dse::levels::f0_weight_factor(wf);
                // Compute the per-block phase/vibrato amount.
                let amp = if ev.seg.key.len() >= 2
                    && ev.seg.mode != SegMode::Sta
                    && e12_pos.is_finite()
                {
                    let first_ph_id = phoneme_id(bank, &ev.seg.key[0]);
                    let second_ph_id = phoneme_id(bank, &ev.seg.key[1]);
                    let note = NoteLengthScale {
                        start: ev.start_blk as i32,
                        end: ev.end_blk as i32,
                        length_offset: ev.split_len as i32,
                        first_id: first_ph_id,
                        second_id: second_ph_id as i32,
                        has_fsrc: true,
                        gate_lo: 0,
                        gate_hi: 0,
                    };
                    let seg = SegmentTable {
                        segment_count: vfsrc.offsets.len() as i32,
                        entries: vec![
                            (vfsrc.frame_align[0], vfsrc.frame_align[1]),
                            (vfsrc.frame_align[4], vfsrc.frame_align[5]),
                        ],
                    };
                    apply_note_length_scale(
                        blk as i32,
                        &note,
                        e12_pos,
                        Some(&seg),
                        true,
                        &|cat, id| match cat {
                            Category::VoicedFricatives => bank.in_group_id(id, "VoicedFricatives"),
                            Category::UnvoicedFricatives => {
                                bank.in_group_id(id, "UnvoicedFricatives")
                            }
                            Category::Whisper => bank.in_group_id(id, "Whisper"),
                            Category::UnvoicedAffricates => {
                                bank.in_group_id(id, "UnvoicedAffricates")
                            }
                            Category::VoicedAffricates => bank.in_group_id(id, "VoicedAffricates"),
                            Category::VoicedPlosives => bank.in_group_id(id, "VoicedPlosives"),
                            Category::UnvoicedPlosives => bank.in_group_id(id, "UnvoicedPlosives"),
                        },
                    )
                } else {
                    0.0
                };
                let fr = crate::dse::synth_block::run_synthesis_block(
                    &mut ctx,
                    &ch_a,
                    &mut eng,
                    phase_state.phase_acc,
                    amp,
                    0.0,
                    note_start,
                    snapshot_after,
                );
                if snapshot_after {
                    residual_pending = true;
                }
                (fr.re, fr.im)
            } else {
                let mut re = vec![0f32; 1025];
                let mut im = vec![0f32; 1025];
                let (re_scaled, im_scaled);
                let (re_src, im_src): (&[f32], &[f32]) = if ch_a_shift != 0.0 {
                    let sc = (10.0f64).powf(f64::from(ch_a_shift) / 20.0) as f32;
                    let mut rs = prep.0.clone();
                    let mut is = prep.1.clone();
                    if rs.len() > 1 {
                        for v in rs[1..].iter_mut() {
                            *v *= sc;
                        }
                    }
                    if is.len() > 1 {
                        for v in is[1..].iter_mut() {
                            *v *= sc;
                        }
                    }
                    re_scaled = rs;
                    im_scaled = is;
                    (&re_scaled[..], &im_scaled[..])
                } else {
                    (&prep.0[..], &prep.1[..])
                };
                let ch_a_t = TailBlockInput {
                    flags: 0x80000037,
                    re: re_src,
                    im: im_src,
                };
                let params_t = [pblk, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
                let rec_t = VoiceTailRecord {
                    idx1: timbre_state.fields[0],
                    idx2: timbre_state.fields[1],
                    pitch: f32::from_bits(timbre_state.fields[2]),
                    y: f32::from_bits(timbre_state.fields[3]),
                    ratio: f32::from_bits(timbre_state.fields[4]),
                    half_rate: timbre_state.half_rate,
                };
                run_tail_block(
                    &timbre,
                    &mut re,
                    &mut im,
                    Some(&ch_a_t),
                    &params_t,
                    curve2,
                    &rec_t,
                    timbre_state.fields[0] != u32::MAX && timbre_state.fields[1] != u32::MAX,
                    true,
                    vfsrc_pitch,
                    0.6,
                    note_type,
                );
                let src_ph = ev.seg.key.first().map(|x| x.as_str()).unwrap_or("");
                if crate::render::phonemes::is_unvoiced_fricative(bank, src_ph) {
                    crate::dse::tail_block::apply_unvoiced_fricative_tail(&mut re, &mut im);
                }
                residual_pending = false;
                for v in eng.levels.resid_levels.iter_mut() {
                    *v = 0.0;
                }
                (re, im)
            };
            let re_eq = fr_re;
            let im_eq = fr_im;
            // Per-block gain scale: attack ramp followed by constant sustain.
            let local_blk = blk as u32;
            let scale = if forced_clean_scale && blk < 86 {
                crate::score::clean_scale(local_blk)
            } else {
                // Attack ramp over the first ~18 blocks of the segment.
                let e =
                    crate::score::clean_e40_dynamics(if local_blk < 18 { local_blk } else { 40 });
                let t = (e - 0.5f32) * 0.8f32;
                let factor = (f64::from(t) + 0.5) as f32;
                let lg = f64::from(0.5f32 * 9.0f32 + 1.0f32).log10() as f32;
                factor * lg
            };
            Some((re_eq, im_eq, scale))
        });
        prev_gate_acc = gate_cur_acc;
        let (re, im, mut scale) = if let Some(v) = frame_opt {
            v
        } else {
            advance_phase_step(&mut phase_state, 0, 0.0, 0);
            residual_pending = false;
            for v in eng.levels.resid_levels.iter_mut() {
                *v = 0.0;
            }
            (vec![0f32; 1025], vec![0f32; 1025], 1.0)
        };
        if let Some(c) = scale_curve {
            if let Some(&v) = c.get(blk) {
                scale = v;
            }
        }
        if let Some(ei) = seg_at[blk] {
            let ev = &events[ei];
            scale *= ev.gain;
        }
        let pcm = pipe.process_frame(&re, &im, scale);
        for v in pcm {
            samples.push(v as f32 / 32768.0);
        }
    }
    samples
}

/// Render one monophonic track to f32 samples (block-aligned, with tail).
pub(crate) fn render_track(
    bank: &DdiBank,
    caches: &mut Caches,
    events_in: &[EventSeg],
    total_blocks: usize,
    forced_clean_scale: bool,
    scale_curve: Option<&[f32]>,
    pitch_curve: Option<&[f32]>,
    dyn_curve: Option<&[f32]>,
    vib_curve: Option<&[f32]>,
    g_curve: Option<&[f32]>,
    c_curve: Option<&[f32]>,
    r_curve: Option<&[f32]>,
) -> Vec<f32> {
    let mut events_storage = events_in.to_vec();
    apply_sta_pitch_variants(bank, &mut events_storage, pitch_curve);
    let events: &[EventSeg] = &events_storage;
    let seg_at = build_segment_block_map(events, total_blocks);
    let (record_calls, lead_calls) =
        collect_record_calls(bank, caches, events, &seg_at, pitch_curve);
    let interpolation_mode = crate::config::var_or("V4_28110_MODE", "all");
    let interpolation_enabled = !interpolation_mode.is_empty();
    let mut record_calls = record_calls;
    if interpolation_enabled && (interpolation_mode == "all" || interpolation_mode == "lead") {
        record_calls.extend(lead_calls);
        record_calls.sort_by_key(|r| r.start);
    }
    let (pre_ctx, pre_ctx_sta) = build_pre_contexts(bank, caches, events, &seg_at, pitch_curve);
    update_record_templates(&mut record_calls, events, &pre_ctx, &pre_ctx_sta);
    render_track_blocks(
        bank,
        caches,
        events,
        &seg_at,
        pitch_curve,
        dyn_curve,
        vib_curve,
        g_curve,
        c_curve,
        r_curve,
        forced_clean_scale,
        scale_curve,
        &record_calls,
        &interpolation_mode,
        interpolation_enabled,
        total_blocks,
    )
}
