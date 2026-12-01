//! [`NumberSpec`]: the range, step and precision of a number field. Pure and toolkit-free.

/// The most decimals a spec shows or rounds to; a step or bound finer than this is cut to it.
const MAX_DECIMALS: u8 = 10;

/// Float error up to which a scaled number counts as whole in [`decimals_of`]: absolute, and
/// relative to the number (so a tiny value is not whole just for being close to 0).
const WHOLE_ABS_TOLERANCE: f64 = 1e-6;
const WHOLE_REL_TOLERANCE: f64 = 1e-9;

/// Range, step grid and display precision of a [`super::NumberInput`].
///
/// Build one with [`NumberSpec::integer`] and the `with_*` builders. A spec is valid when every
/// bound is finite, `min <= max` and `step > 0` ([`NumberSpec::is_valid`]); the builders and
/// [`super::NumberInput`] check that with `debug_assert!`, since a spec is fixed in code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberSpec {
    pub min: f64,
    pub max: f64,
    /// The step of Up/Down, the wheel and the −/+ buttons. Steps land on the grid `min + k·step`.
    pub step: f64,
    /// Decimals shown, and the precision typed values are rounded to. A finer step or `min`
    /// raises it (see [`NumberSpec::effective_decimals`]), so every grid point shows exactly.
    pub decimals: u8,
}

impl NumberSpec {
    /// Whole numbers from `min` to `max`, step 1.
    pub fn integer(min: f64, max: f64) -> Self {
        let spec = Self {
            min,
            max,
            step: 1.0,
            decimals: 0,
        };
        debug_assert!(spec.is_valid(), "invalid number spec {spec:?}");
        spec
    }

    /// The same range with another step.
    pub fn with_step(self, step: f64) -> Self {
        let spec = Self { step, ..self };
        debug_assert!(spec.is_valid(), "invalid number spec {spec:?}");
        spec
    }

    /// The same range with another display precision.
    pub fn with_decimals(self, decimals: u8) -> Self {
        Self { decimals, ..self }
    }

    /// Whether the bounds are finite, ordered, and the step positive.
    pub fn is_valid(&self) -> bool {
        self.min.is_finite()
            && self.max.is_finite()
            && self.step.is_finite()
            && self.min <= self.max
            && self.step > 0.0
    }

    /// `value` limited to the range. NaN becomes `min`.
    pub fn clamp(&self, value: f64) -> f64 {
        if value.is_nan() {
            return self.min;
        }
        value.max(self.min).min(self.max)
    }

    /// The grid point `dir` steps away from `value` (`dir` is usually ±1), clamped.
    ///
    /// An off-grid value first snaps to the grid point on the stepping side, so one Up from 2.4
    /// with step 1 gives 3, not 3.4. The result is rounded to the step's precision, so stepping
    /// never shows float drift.
    pub fn step(&self, value: f64, dir: i32) -> f64 {
        if !value.is_finite() {
            return self.clamp(value);
        }
        // Slack so that a value a float error off a grid point counts as on it.
        const SLACK: f64 = 1e-9;
        let index = (value - self.min) / self.step;
        let base = match dir.signum() {
            1 => (index + SLACK).floor(),
            -1 => (index - SLACK).ceil(),
            _ => index.round(),
        };
        let raw = self.min + (base + f64::from(dir)) * self.step;
        self.clamp(round_to(raw, self.effective_decimals()))
    }

    /// Parses typed text: an optional sign, digits and one decimal point (`-3`, `.5`, `2.`).
    /// Anything else (empty text, `1e3`, `inf`, `NaN`, letters) is `None`. A parsed value is
    /// rounded to [`NumberSpec::effective_decimals`] and clamped.
    pub fn parse(&self, text: &str) -> Option<f64> {
        self.parse_unrounded(text)
            .map(|value| self.clamp(round_to(value, self.effective_decimals())))
    }

    /// Like [`NumberSpec::parse`], but only clamped, not rounded: the base for stepping from
    /// typed text, so one Up from a typed `2.6` with step 1 gives 3 (a rounded base would give 4).
    pub fn parse_unrounded(&self, text: &str) -> Option<f64> {
        let text = text.trim();
        let unsigned = text.strip_prefix(['-', '+']).unwrap_or(text);
        let digits = unsigned.chars().filter(char::is_ascii_digit).count();
        let points = unsigned.chars().filter(|c| *c == '.').count();
        if digits == 0 || points > 1 || digits + points != unsigned.len() {
            return None;
        }
        let value: f64 = text.parse().ok()?;
        value.is_finite().then(|| self.clamp(value))
    }

    /// `value` with [`NumberSpec::effective_decimals`] decimals (never `-0`).
    pub fn format(&self, value: f64) -> String {
        let text = format!("{:.*}", usize::from(self.effective_decimals()), value);
        let zero = text
            .trim_start_matches('-')
            .chars()
            .all(|c| c == '0' || c == '.');
        if zero {
            text.trim_start_matches('-').to_owned()
        } else {
            text
        }
    }

    /// The decimals values are shown and rounded with: [`NumberSpec::decimals`], raised to those
    /// of `step`, `min` and `max` so every grid point shows exactly (`integer(0, 10).with_step(0.5)`
    /// shows `0.5`, not `0`), at most 10.
    pub fn effective_decimals(&self) -> u8 {
        decimals_of(self.step)
            .max(decimals_of(self.min))
            .max(decimals_of(self.max))
            .max(self.decimals)
            .min(MAX_DECIMALS)
    }
}

/// The fewest decimals (up to [`MAX_DECIMALS`]) that write `value` exactly, give or take float
/// error relative to its size (so `1e-7` needs 7, not 0).
fn decimals_of(value: f64) -> u8 {
    (0..MAX_DECIMALS)
        .find(|&d| {
            let scaled = value * 10f64.powi(i32::from(d));
            let error = (scaled - scaled.round()).abs();
            error <= WHOLE_ABS_TOLERANCE && error <= scaled.abs() * WHOLE_REL_TOLERANCE
        })
        .unwrap_or(MAX_DECIMALS)
}

/// `value` rounded half away from zero to `decimals` decimals.
fn round_to(value: f64, decimals: u8) -> f64 {
    let scale = 10f64.powi(i32::from(decimals));
    (value * scale).round() / scale
}
