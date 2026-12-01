//! Dominant colour of cover art: a median-cut variant over a 32x32
//! downsample, replacing Classic's `useImageDominantColor` canvas average.
//!
//! Median cut splits the colour space into boxes of similar colours; the box
//! holding the most pixels is the dominant one, and its mean is the colour.
//! Unlike a plain average, two strong colours do not blend into a muddy third.

use image::RgbaImage;

/// Side of the square downsample the colour is computed on.
pub const SAMPLE_SIDE: u32 = 32;
/// How many boxes median cut splits the samples into.
const MAX_BOXES: usize = 8;
/// Pixels at or below this alpha are ignored (transparent borders).
const MIN_ALPHA: u8 = 128;
/// Classic's floor for accent luminance on the dark theme.
const MIN_ACCENT_LUMINANCE: f32 = 80.0;

/// An opaque 8-bit sRGB colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    /// Perceived luminance (BT.601), 0 to 255.
    pub fn luminance(self) -> f32 {
        0.299 * f32::from(self.r) + 0.587 * f32::from(self.g) + 0.114 * f32::from(self.b)
    }

    /// The colour brightened to read as an accent on a dark surface (Classic
    /// parity: every channel is scaled by `80 / luminance`, clamped at 255,
    /// so saturated dark colours may end below 80). Colours at 80 or above
    /// are unchanged.
    pub fn accent(self) -> Rgb {
        let luminance = self.luminance();
        if luminance >= MIN_ACCENT_LUMINANCE {
            return self;
        }
        let boost = MIN_ACCENT_LUMINANCE / luminance.max(1.0);
        let lift = |channel: u8| (f32::from(channel) * boost).round().min(255.0) as u8;
        Rgb {
            r: lift(self.r),
            g: lift(self.g),
            b: lift(self.b),
        }
    }

    /// The colour as gpui's `Hsla`, fully opaque.
    pub fn to_hsla(self) -> gpui::Hsla {
        gpui::Rgba {
            r: f32::from(self.r) / 255.0,
            g: f32::from(self.g) / 255.0,
            b: f32::from(self.b) / 255.0,
            a: 1.0,
        }
        .into()
    }
}

/// The dominant colour of `sample` (expected to be about [`SAMPLE_SIDE`]
/// square), or `None` when it has no opaque pixel.
pub fn dominant_colour(sample: &RgbaImage) -> Option<Rgb> {
    let pixels: Vec<[u8; 3]> = sample
        .pixels()
        .filter(|pixel| pixel.0[3] > MIN_ALPHA)
        .map(|pixel| [pixel.0[0], pixel.0[1], pixel.0[2]])
        .collect();
    if pixels.is_empty() {
        return None;
    }
    let mut boxes = vec![pixels];
    while boxes.len() < MAX_BOXES {
        // Split the box whose widest channel spans the most, weighted by size,
        // so large uniform areas are not split before small noisy ones matter.
        let Some((index, channel)) = boxes
            .iter()
            .enumerate()
            .filter(|(_, pixels)| pixels.len() > 1)
            .map(|(index, pixels)| {
                let (channel, range) = widest_channel(pixels);
                (index, channel, range as usize * pixels.len())
            })
            .filter(|&(_, _, score)| score > 0)
            .max_by_key(|&(_, _, score)| score)
            .map(|(index, channel, _)| (index, channel))
        else {
            break;
        };
        let mut pixels = boxes.swap_remove(index);
        pixels.sort_unstable_by_key(|pixel| pixel[channel]);
        let upper = pixels.split_off(pixels.len() / 2);
        boxes.push(pixels);
        boxes.push(upper);
    }
    let largest = boxes.iter().max_by_key(|pixels| pixels.len())?;
    Some(mean(largest))
}

/// The channel (0 = red, 1 = green, 2 = blue) with the widest range, and
/// that range.
fn widest_channel(pixels: &[[u8; 3]]) -> (usize, u8) {
    (0..3)
        .map(|channel| {
            let (low, high) = pixels
                .iter()
                .fold((u8::MAX, u8::MIN), |(low, high), pixel| {
                    (low.min(pixel[channel]), high.max(pixel[channel]))
                });
            (channel, high - low)
        })
        .max_by_key(|&(_, range)| range)
        .unwrap_or((0, 0))
}

fn mean(pixels: &[[u8; 3]]) -> Rgb {
    let count = pixels.len().max(1) as u64;
    let sum = |channel: usize| pixels.iter().map(|p| u64::from(p[channel])).sum::<u64>();
    let average = |channel: usize| ((sum(channel) + count / 2) / count) as u8;
    Rgb {
        r: average(0),
        g: average(1),
        b: average(2),
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::{dominant_colour, Rgb};

    fn split(top: [u8; 4], bottom: [u8; 4], top_rows: u32) -> RgbaImage {
        RgbaImage::from_fn(32, 32, |_, y| Rgba(if y < top_rows { top } else { bottom }))
    }

    #[test]
    fn a_solid_image_is_its_own_colour() {
        let image = split([10, 120, 200, 255], [10, 120, 200, 255], 32);
        assert_eq!(
            dominant_colour(&image),
            Some(Rgb {
                r: 10,
                g: 120,
                b: 200
            })
        );
    }

    #[test]
    fn the_larger_area_wins_without_blending() {
        // 24 rows red, 8 rows blue: an average would be purple.
        let image = split([220, 20, 20, 255], [20, 20, 220, 255], 24);
        assert_eq!(
            dominant_colour(&image),
            Some(Rgb {
                r: 220,
                g: 20,
                b: 20
            })
        );
    }

    #[test]
    fn transparent_pixels_are_ignored() {
        let image = split([0, 0, 0, 0], [30, 200, 60, 255], 28);
        assert_eq!(
            dominant_colour(&image),
            Some(Rgb {
                r: 30,
                g: 200,
                b: 60
            })
        );
        assert_eq!(dominant_colour(&split([1, 2, 3, 0], [1, 2, 3, 0], 0)), None);
    }

    #[test]
    fn accent_lifts_dark_colours_only() {
        let dark = Rgb { r: 20, g: 10, b: 5 };
        let lifted = dark.accent();
        assert!(lifted.luminance() >= 79.0, "{lifted:?}");
        assert!(lifted.r > lifted.g && lifted.g > lifted.b, "hue kept");
        let bright = Rgb {
            r: 200,
            g: 180,
            b: 90,
        };
        assert_eq!(bright.accent(), bright);
        assert_eq!(Rgb { r: 0, g: 0, b: 0 }.accent(), Rgb { r: 0, g: 0, b: 0 });
    }
}
