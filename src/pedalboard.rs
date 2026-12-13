//! The signal chain: guitar -> [tuner tap] -> {GE-7, dynamic EQ, AC-3, overdrive, TS10, JB-2, distortion, MD-2, ML-2, NS-2, chorus, flanger, phaser, reverb in any order}
//! -> AMP -> CAB (neural models, fixed) -> RC-5 looper (always last) -> [tuner mute] -> out. Owns the meters. Changing the order dips the output for ~5 ms, swaps while silent, and fades back (no click).
use crate::ac3::Ac3;
use crate::ts10::Ts10;
use crate::chorus::Chorus;
use crate::dsp::MetalZone;
use crate::dyneq::DynEq;
use crate::flanger::Flanger;
use crate::ge7::Ge7;
use crate::jb2::Jb2;
use crate::looper::Looper;
use crate::md2::Md2;
use crate::ml2::Ml2;
use crate::ns2::Ns2;
use crate::overdrive::Overdrive;
use crate::params::{Chain, Params, FX_AC3, FX_TS10, FX_CHORUS, FX_DIST, FX_DYNEQ, FX_FLANGER, FX_GE7, FX_JB2, FX_MD2, FX_ML2, FX_NS2, FX_OVERDRIVE, FX_PHASER, FX_REVERB, P};
use crate::phaser::Phaser;
use crate::reverb::Reverb;
use crate::rig::{self, Stage, StageParams};
use crate::tuner::Ring;
use std::sync::Arc;

pub struct Pedalboard {
    pub dist: MetalZone,
    pub flanger: Flanger,
    pub phaser: Phaser,
    pub overdrive: Overdrive,
    pub chorus: Chorus,
    pub reverb: Reverb,
    pub md2: Md2,
    pub ml2: Ml2,
    pub jb2: Jb2,
    pub ns2: Ns2,
    pub ac3: Ac3,
    pub ts10: Ts10,
    pub ge7: Ge7,
    pub dyneq: DynEq,
    pub amp: Stage,
    pub cab: Stage,
    pub looper: Looper,
    params: Arc<Params>,
    ring: Arc<Ring>,      // the tuner listens to the clean input through this
    mute: f64,            // smoothed output gain used by the tuner's mute (1 = audible)
    order: Chain,         // order currently being processed
    swap_fade: f32,       // 1 = normal; ramps to 0 and back around an order change
    scratch: Vec<f32>,    // lets the (out-of-place) distortion run in the middle of the chain
}

const CHUNK: usize = 8192;
const SWAP_STEP: f32 = 1.0 / 240.0;   // 240 samples ~ 5 ms at 48 kHz

impl Pedalboard {
    pub fn new(sample_rate: f64, params: Arc<Params>) -> Self {
        let order = params.chain_order();
        Pedalboard {
            dist: MetalZone::new(sample_rate, params.clone()),
            flanger: Flanger::new(sample_rate, params.clone()),
            phaser: Phaser::new(sample_rate, params.clone()),
            overdrive: Overdrive::new(sample_rate, params.clone()),
            chorus: Chorus::new(sample_rate, params.clone()),
            reverb: Reverb::new(sample_rate, params.clone()),
            md2: Md2::new(sample_rate, params.clone()),
            ml2: Ml2::new(sample_rate, params.clone()),
            jb2: Jb2::new(sample_rate, params.clone()),
            ns2: Ns2::new(sample_rate, params.clone()),
            ac3: Ac3::new(sample_rate, params.clone()),
            ts10: Ts10::new(sample_rate, params.clone()),
            ge7: Ge7::new(sample_rate, params.clone()),
            dyneq: DynEq::new(sample_rate, params.clone()),
            amp: Stage::new(params.amp.clone(), sample_rate, params.get(P::AmpBypass) < 0.5),
            cab: Stage::new(params.cab.clone(), sample_rate, params.get(P::CabBypass) < 0.5),
            looper: Looper::new(sample_rate, params.clone()),
            params,
            ring: Arc::new(Ring::new()),
            mute: 1.0,
            order,
            swap_fade: 1.0,
            scratch: vec![0.0; CHUNK],
        }
    }

    /// Shared with the tuner's analysis thread.
    pub fn tuner_ring(&self) -> Arc<Ring> { self.ring.clone() }

    pub fn snap_parameters(&mut self) {
        self.dist.snap_parameters();
        self.flanger.snap_parameters();
        self.phaser.snap_parameters();
        self.overdrive.snap_parameters();
        self.chorus.snap_parameters();
        self.reverb.snap_parameters();
        self.md2.snap_parameters();
        self.ml2.snap_parameters();
        self.jb2.snap_parameters();
        self.ns2.snap_parameters();
        self.ac3.snap_parameters();
        self.ts10.snap_parameters();
        self.ge7.snap_parameters();
        self.dyneq.snap_parameters();
        self.looper.snap_parameters();
        self.amp.snap(self.params.get(P::AmpBypass) < 0.5);
        self.cab.snap(self.params.get(P::CabBypass) < 0.5);
    }

    /// Real-time safe. `input.len() == output.len()`.
    pub fn process(&mut self, input: &[f32], output: &mut [f32]) {
        let pin = input.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.ring.push(input);                      // clean guitar, before any effect

        // Effects run in the user's order. When the order changes, fade out, switch while silent, fade back in.
        // Segments are cut at the exact sample where the fade reaches zero, so the new order starts on a clean sample.
        let wanted = self.params.chain_order();
        let n = input.len();
        let mut pos = 0;
        while pos < n {
            let mut len = (n - pos).min(CHUNK);
            if self.order != wanted {
                len = len.min(((self.swap_fade / SWAP_STEP).ceil() as usize).max(1));
            }
            let (i, o) = (&input[pos..pos + len], &mut output[pos..pos + len]);
            o.copy_from_slice(i);
            for id in self.order {
                match id {
                    FX_DIST => {
                        self.scratch[..len].copy_from_slice(o);
                        self.dist.process(&self.scratch[..len], o);
                    }
                    FX_FLANGER => self.flanger.process_in_place(o),
                    FX_PHASER => self.phaser.process_in_place(o),
                    FX_OVERDRIVE => self.overdrive.process_in_place(o),
                    FX_CHORUS => self.chorus.process_in_place(o),
                    FX_MD2 => self.md2.process_in_place(o),
                    FX_ML2 => self.ml2.process_in_place(o),
                    FX_JB2 => self.jb2.process_in_place(o),
                    FX_AC3 => self.ac3.process_in_place(o),
                    FX_TS10 => self.ts10.process_in_place(o),
                    FX_GE7 => self.ge7.process_in_place(o),
                    FX_DYNEQ => self.dyneq.process_in_place(o),
                    FX_NS2 => self.ns2.process_in_place(o, i),      // `i` = the clean guitar for this segment: what the NS-2 listens to with LOOP on
                    FX_REVERB => self.reverb.process_in_place(o),
                    _ => {}
                }
            }
            if self.order != wanted || self.swap_fade < 1.0 {
                for v in o.iter_mut() {
                    if self.order != wanted {
                        self.swap_fade -= SWAP_STEP;
                        if self.swap_fade <= 0.0 { self.swap_fade = 0.0; self.order = wanted; }
                    } else if self.swap_fade < 1.0 {
                        self.swap_fade = (self.swap_fade + SWAP_STEP).min(1.0);
                    }
                    *v *= self.swap_fade;
                }
            }
            pos += len;
        }

        // The amp and the cabinet: the last two stages, fixed in place (models picked at run time).
        let auto = self.params.get(P::RigNorm) >= 0.5;
        self.amp.process(output, StageParams {
            on: self.params.get(P::AmpBypass) < 0.5, auto_level: auto,
            input_gain: 10f64.powf(rig::input_db(self.params.get(P::AmpInput)) / 20.0) as f32, level: rig::level_gain(self.params.get(P::AmpLevel)) as f32,
        });
        self.cab.process(output, StageParams {
            on: self.params.get(P::CabBypass) < 0.5, auto_level: auto, input_gain: 1.0, level: rig::level_gain(self.params.get(P::CabLevel)) as f32,
        });

        // The looper records/plays the finished sound, so it sits after the chain and before the tuner mute.
        self.looper.process_in_place(output);

        // Tuner engaged + "mute" on: fade the output to silence (~10 ms) so tuning is silent and click-free.
        let muted = self.params.get(P::TnBypass) < 0.5 && self.params.get(P::TnMute) >= 0.5;
        let target = if muted { 0.0 } else { 1.0 };
        if self.mute != 1.0 || muted {
            for o in output.iter_mut() { self.mute += (target - self.mute) * 0.002; *o *= self.mute as f32; }
            if (self.mute - target).abs() < 1e-4 { self.mute = target; }
        }
        let pout = output.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        Params::raise(&self.params.peak_in, pin as f64);
        Params::raise(&self.params.peak_out, pout as f64);
    }
}
