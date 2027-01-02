//! DSP modules for the synthesis engine.
//!
//! Each module covers one stage of the pipeline:
//!
//! | module | role |
//! |---|---|
//! | `channel` | channel/context blending across frames |
//! | `context` | frame context construction |
//! | `levels` | harmonic level and residual smoothing |
//! | `fft` | real forward and backward DFT helpers |
//! | `output` | spectral packing, inverse DFT, overlap-add and PCM output |
//! | `profiles` | voicebank element profiles and tail gain |
//! | `resonance` | resonance row tables and envelope evaluation |
//! | `spectral` | synthesis table, phase generation and output frame |
//! | `templates` | template and context field copies |
//! | `row_smooth` | row-level smoothing across note transitions |
//! | `synth_block` | per-block synthesis path |
//! | `tail_block` | tail block rendering |
//! | `phase_step` | per-block phase step state |
//! | `pitch_align` | pitch alignment helpers |
//! | `note_scale` | note-length scaling from segment position |
//! | `timbre` | resonance timbre response adjustment |
//! | `window` | analysis and output window builders |

pub mod channel;
pub mod context;
pub mod fft;
pub mod levels;
pub mod note_scale;
pub mod output;
pub mod phase_step;
pub mod pitch_align;
pub mod profiles;
pub mod resonance;
pub mod row_smooth;
pub mod spectral;
pub mod synth_block;
pub mod tail_block;
pub mod templates;
pub mod timbre;
pub mod window;
