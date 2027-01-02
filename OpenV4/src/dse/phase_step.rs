//! Per-block timing/phase step state used by phase generation.
//!
//! The low byte of the gate word is 1 for active blocks and 0 after the tail
//! (blocks 0..85 are active, blocks 86 and later are silent).
//! When the low byte is 0 all four fields are cleared. Otherwise:
//!
//! * `value` = `ctx.pitch` when the sign bit of `ctx.flags` is clear;
//!   else if `ctx.pitch != -FLT_MAX`: `f32(pow(2, pitch/1200.0) * 440.0)`;
//!   else `0.0`;
//! * first call (`counter == 0`): `ratio = 1.0f / value`, `acc = 0`;
//! * later calls:
//!   `sum = f32(prev_value + value)`; `ratio = f32(2.0f / sum)`;
//!   `x = f32(acc + f32(double(clock_scale) / f64::from(ratio)))`;
//!   `acc = f32(x - f32(floor(f64::from(x))))`;
//! * `counter += 1`, `prev_value = value`.
//!
//! `clock_scale` is a double constant computed at song setup from the score
//! clock; in the reference take it is `0.00580498855561018`.

const FLT_MAX_NEG: f32 = -3.4028234663852886e38;

#[derive(Clone, Debug)]
pub struct PhaseStepState {
    pub step_ratio: f32,
    pub phase_acc: f32,
    pub block_count: i32,
    pub prev_value: f32,
    /// Song clock ratio constant used for phase accumulation.
    pub clock_scale: f64,
}

impl Default for PhaseStepState {
    fn default() -> Self {
        Self {
            step_ratio: 0.0,
            phase_acc: 0.0,
            block_count: 0,
            prev_value: 0.0,
            clock_scale: 0.00580498855561018,
        }
    }
}

#[inline]
pub fn value_from_pitch(flags: u32, pitch: f32) -> f32 {
    if (flags & 0x8000_0000) == 0 {
        pitch
    } else if pitch == FLT_MAX_NEG {
        0.0
    } else {
        (2.0f64.powf(f64::from(pitch) / 1200.0) * 440.0) as f32
    }
}

/// Advance the phase step state for one block.
pub fn advance_phase_step(
    state: &mut PhaseStepState,
    ctx_flags: u32,
    ctx_pitch: f32,
    gate_flags: u32,
) {
    if (gate_flags & 0xff) == 0 {
        state.step_ratio = 0.0;
        state.phase_acc = 0.0;
        state.block_count = 0;
        state.prev_value = 0.0;
        return;
    }
    let value = value_from_pitch(ctx_flags, ctx_pitch);
    if state.block_count == 0 {
        state.step_ratio = 1.0f32 / value;
        state.phase_acc = 0.0;
        state.prev_value = value;
    } else {
        let sum = state.prev_value + value;
        let ratio = 2.0f32 / sum;
        state.step_ratio = ratio;
        let d = state.clock_scale / f64::from(ratio);
        let d32 = d as f32;
        let x = state.phase_acc + d32;
        let fl = f64::from(x).floor() as f32;
        state.phase_acc = x - fl;
        state.prev_value = value;
    }
    state.block_count = state.block_count.wrapping_add(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_from_pitch_branches() {
        assert_eq!(value_from_pitch(0, 12.0), 12.0);
        assert_eq!(value_from_pitch(0x8000_0000, FLT_MAX_NEG), 0.0);
        assert_eq!(value_from_pitch(0x8000_0000, 0.0), 440.0);
    }
}
