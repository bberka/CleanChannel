use cleanchannel_core::EqSettings;
use std::f32::consts::PI;

#[derive(Clone, Copy, Default)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    fn normalized(b0: f32, b1: f32, b2: f32, a0: f32, a1: f32, a2: f32) -> Self {
        if !a0.is_finite() || a0.abs() < f32::EPSILON {
            return Self::default();
        }
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: a1 / a0,
            a2: a2 / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn low_shelf(sample_rate: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * 180.0 / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin * 0.5 * std::f32::consts::SQRT_2;
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a_plus_one = a + 1.0;
        let a_minus_one = a - 1.0;
        Self::normalized(
            a * (a_plus_one - a_minus_one * cos + two_sqrt_a_alpha),
            2.0 * a * (a_minus_one - a_plus_one * cos),
            a * (a_plus_one - a_minus_one * cos - two_sqrt_a_alpha),
            a_plus_one + a_minus_one * cos + two_sqrt_a_alpha,
            -2.0 * (a_minus_one + a_plus_one * cos),
            a_plus_one + a_minus_one * cos - two_sqrt_a_alpha,
        )
    }

    fn high_shelf(sample_rate: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * 4200.0 / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin * 0.5 * std::f32::consts::SQRT_2;
        let two_sqrt_a_alpha = 2.0 * a.sqrt() * alpha;
        let a_plus_one = a + 1.0;
        let a_minus_one = a - 1.0;
        Self::normalized(
            a * (a_plus_one + a_minus_one * cos + two_sqrt_a_alpha),
            -2.0 * a * (a_minus_one + a_plus_one * cos),
            a * (a_plus_one + a_minus_one * cos - two_sqrt_a_alpha),
            a_plus_one - a_minus_one * cos + two_sqrt_a_alpha,
            2.0 * (a_minus_one - a_plus_one * cos),
            a_plus_one - a_minus_one * cos - two_sqrt_a_alpha,
        )
    }

    fn peaking(sample_rate: f32, gain_db: f32) -> Self {
        let a = 10f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * 1100.0 / sample_rate;
        let (sin, cos) = w0.sin_cos();
        let alpha = sin / (2.0 * 0.9);
        Self::normalized(
            1.0 + alpha * a,
            -2.0 * cos,
            1.0 - alpha * a,
            1.0 + alpha / a,
            -2.0 * cos,
            1.0 - alpha / a,
        )
    }

    #[inline]
    fn process(&mut self, input: f32) -> f32 {
        let output = self.b0 * input + self.z1;
        self.z1 = self.b1 * input - self.a1 * output + self.z2;
        self.z2 = self.b2 * input - self.a2 * output;
        if output.is_finite() {
            output
        } else {
            self.z1 = 0.0;
            self.z2 = 0.0;
            0.0
        }
    }
}

/// Allocation-free three-band EQ, gain, and mute processor for one channel.
pub struct ChannelDsp {
    sample_rate: f32,
    low: Biquad,
    mid: Biquad,
    high: Biquad,
    eq_settings: Option<EqSettings>,
    eq_active: bool,
    gain: f32,
    target_gain: f32,
    smoothing: f32,
    muted: bool,
}

const PARAMETER_TIME_CONSTANT_SECONDS: f32 = 0.005;

impl ChannelDsp {
    pub fn new(sample_rate: f32, eq: &EqSettings, volume: f32, muted: bool) -> Self {
        let target_gain = if muted { 0.0 } else { volume.clamp(0.0, 1.0) };
        let mut dsp = Self {
            sample_rate,
            low: Biquad::default(),
            mid: Biquad::default(),
            high: Biquad::default(),
            eq_settings: None,
            eq_active: false,
            gain: target_gain,
            target_gain,
            smoothing: smoothing_coefficient(sample_rate),
            muted,
        };
        dsp.configure_eq(eq);
        dsp
    }

    fn configure_eq(&mut self, eq: &EqSettings) {
        if self.eq_settings.as_ref() == Some(eq) {
            return;
        }
        self.eq_settings = Some(eq.clone());
        self.eq_active = eq.enabled
            && self.sample_rate.is_finite()
            && self.sample_rate > 0.0
            && self.sample_rate >= 8000.0;
        if self.eq_active {
            self.low = Biquad::low_shelf(self.sample_rate, eq.low_gain_db);
            self.mid = Biquad::peaking(self.sample_rate, eq.mid_gain_db);
            self.high = Biquad::high_shelf(self.sample_rate, eq.high_gain_db);
        } else {
            self.low = Biquad::default();
            self.mid = Biquad::default();
            self.high = Biquad::default();
        }
    }

    /// Update parameters without allocating. Coefficients are only rebuilt
    /// when a value actually changes.
    pub fn update(&mut self, eq: &EqSettings, volume: f32, muted: bool) {
        self.muted = muted;
        self.target_gain = if muted { 0.0 } else { volume.clamp(0.0, 1.0) };
        self.configure_eq(eq);
    }

    #[inline]
    pub fn process(&mut self, sample: f32) -> f32 {
        if self.muted {
            self.gain = 0.0;
            return 0.0;
        }
        self.gain += (self.target_gain - self.gain) * self.smoothing;
        let filtered = if self.eq_active {
            self.high
                .process(self.mid.process(self.low.process(sample)))
        } else {
            sample
        };
        let output = filtered * self.gain;
        if output.is_finite() {
            output
        } else {
            0.0
        }
    }
}

fn smoothing_coefficient(sample_rate: f32) -> f32 {
    if !sample_rate.is_finite() || sample_rate <= 0.0 {
        return 1.0;
    }
    (1.0 - (-1.0 / (sample_rate * PARAMETER_TIME_CONSTANT_SECONDS)).exp()).clamp(0.0001, 1.0)
}

/// One source bus with its DSP and oscillator phase.
pub struct Bus {
    dsp: ChannelDsp,
    phase: f32,
    frequency: f32,
}

impl Bus {
    pub fn new(
        sample_rate: f32,
        eq: &EqSettings,
        volume: f32,
        muted: bool,
        frequency: f32,
    ) -> Self {
        Self {
            dsp: ChannelDsp::new(sample_rate, eq, volume, muted),
            phase: 0.0,
            frequency,
        }
    }

    pub fn update(&mut self, eq: &EqSettings, volume: f32, muted: bool) {
        self.dsp.update(eq, volume, muted);
    }

    /// Render one mono sample from either a test oscillator or an external
    /// source (for example a microphone sample).
    #[inline]
    pub fn render(&mut self, sample_rate: f32, tone_active: bool, external: f32) -> f32 {
        let source = if tone_active {
            let value = (self.phase * 2.0 * PI).sin() * 0.12;
            if sample_rate.is_finite() && sample_rate > 0.0 {
                self.phase = (self.phase + self.frequency / sample_rate).fract();
            }
            value
        } else {
            external
        };
        self.dsp.process(source)
    }
}

/// Mix multiple mono buses into stereo interleaved frames, writing the same
/// mono mix to every output channel.
pub fn mix_sample(
    buses: &mut [Bus],
    sample_rate: f32,
    mask: u8,
    tones: &[bool; 4],
    external_mic: f32,
) -> f32 {
    let mut sum = 0.0;
    for (index, bus) in buses.iter_mut().enumerate() {
        if mask & (1 << index) == 0 {
            continue;
        }
        let tone = tones.get(index).copied().unwrap_or(false);
        let external = if index == 3 { external_mic } else { 0.0 };
        sum += bus.render(sample_rate, tone, external);
    }
    sum.clamp(-1.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|sample| sample * sample).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn mute_outputs_silence_immediately() {
        let mut dsp = ChannelDsp::new(48_000.0, &EqSettings::default(), 1.0, true);
        assert_eq!(dsp.process(1.0), 0.0);
    }

    #[test]
    fn flat_bypass_applies_target_gain() {
        let mut dsp = ChannelDsp::new(48_000.0, &EqSettings::default(), 0.5, false);
        assert!((dsp.process(1.0) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn low_shelf_boosts_low_frequency() {
        let eq = EqSettings {
            enabled: true,
            low_gain_db: 12.0,
            mid_gain_db: 0.0,
            high_gain_db: 0.0,
        };
        let mut dsp = ChannelDsp::new(48_000.0, &eq, 1.0, false);
        let mut output = Vec::with_capacity(24_000);
        for index in 0..24_000 {
            let input = (index as f32 * 2.0 * PI * 100.0 / 48_000.0).sin();
            output.push(dsp.process(input));
        }
        let input_rms = (0.5f32).sqrt();
        assert!(
            rms(&output) > input_rms * 2.0,
            "low shelf should noticeably boost 100 Hz"
        );
    }

    #[test]
    fn high_shelf_boosts_high_frequency() {
        let eq = EqSettings {
            enabled: true,
            low_gain_db: 0.0,
            mid_gain_db: 0.0,
            high_gain_db: 9.0,
        };
        let mut dsp = ChannelDsp::new(48_000.0, &eq, 1.0, false);
        let mut output = Vec::with_capacity(24_000);
        for index in 0..24_000 {
            let input = (index as f32 * 2.0 * PI * 8000.0 / 48_000.0).sin();
            output.push(dsp.process(input));
        }
        assert!(
            rms(&output) > 0.5f32.sqrt() * 1.8,
            "high shelf should boost 8 kHz"
        );
    }

    #[test]
    fn disabled_eq_is_bypassed() {
        let eq = EqSettings {
            enabled: false,
            low_gain_db: 24.0,
            mid_gain_db: 24.0,
            high_gain_db: 24.0,
        };
        let mut dsp = ChannelDsp::new(48_000.0, &eq, 1.0, false);
        assert!((dsp.process(0.25) - 0.25).abs() < 1e-6);
    }

    #[test]
    fn parameter_changes_do_not_produce_non_finite_output() {
        let mut dsp = ChannelDsp::new(48_000.0, &EqSettings::default(), 1.0, false);
        let eq = EqSettings {
            enabled: true,
            low_gain_db: 12.0,
            mid_gain_db: -8.0,
            high_gain_db: 4.0,
        };
        for index in 0..10_000 {
            if index % 1000 == 0 {
                dsp.update(&eq, 0.8, false);
            }
            assert!(dsp.process((index as f32 * 0.02).sin()).is_finite());
        }
    }
}
