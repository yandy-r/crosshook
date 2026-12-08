//! Approval bookkeeping for the offscreen pixel snapshots: where approved
//! images live, where actual, reference and diff images go, and the hash
//! check that decides whether a capture still matches its approved image.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{ensure, Result};
use image::{Rgba, RgbaImage};
use sha2::{Digest as _, Sha256};

/// One worker's approval state.
pub(super) struct Approvals {
    approved: PathBuf,
    artifacts: PathBuf,
    reference: Option<PathBuf>,
    bless: bool,
    changed: Vec<String>,
    unapproved: Vec<String>,
}

impl Approvals {
    /// Reads the artifact, reference and bless settings from the
    /// environment, as the CI job sets them.
    pub(super) fn from_env() -> Result<Self> {
        let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let artifacts = env::var_os("CROSSHOOK_SNAPSHOT_ARTIFACTS")
            .map(PathBuf::from)
            .unwrap_or_else(|| crate_dir.join("../../target/ui-snapshots"));
        fs::create_dir_all(&artifacts)?;
        Ok(Self {
            approved: crate_dir.join("tests/snapshots"),
            artifacts,
            reference: env::var_os("CROSSHOOK_SNAPSHOT_REFERENCE_DIR").map(PathBuf::from),
            bless: env::var("CROSSHOOK_UPDATE_SNAPSHOTS").as_deref() == Ok("1"),
            changed: Vec::new(),
            unapproved: Vec::new(),
        })
    }

    /// Saves `actual` as an artifact, writes diffs against the approved and
    /// PR-base images, and either blesses it or records whether it differs
    /// from (or lacks) an approved hash. Every case runs before the worker
    /// fails, so one run uploads every image for review.
    pub(super) fn check(
        &mut self,
        name: &str,
        viewport: (u32, u32),
        actual: &RgbaImage,
    ) -> Result<()> {
        ensure!(
            actual.dimensions() == viewport,
            "{name}: unexpected viewport {:?}",
            actual.dimensions()
        );
        ensure!(
            actual.pixels().any(|pixel| pixel != actual.get_pixel(0, 0)),
            "{name}: offscreen renderer returned a flat image"
        );
        actual.save(self.artifacts.join(format!("{name}.actual.png")))?;

        let image_path = self.approved.join(format!("{name}.png"));
        let hash_path = self.approved.join(format!("{name}.sha256"));
        let actual_hash = hash(actual);
        if image_path.is_file() {
            let previous = image::open(&image_path)?.into_rgba8();
            if &previous != actual {
                save_diff(name, &previous, actual, &self.artifacts, "approved")?;
            }
        }
        if let Some(reference) = &self.reference {
            let path = reference.join(format!("{name}.png"));
            if path.is_file() {
                let previous = image::open(path)?.into_rgba8();
                if &previous != actual {
                    save_diff(name, &previous, actual, &self.artifacts, "base")?;
                }
            }
        }
        if self.bless {
            actual.save(&image_path)?;
            fs::write(&hash_path, format!("{actual_hash}\n"))?;
        } else if !hash_path.is_file() || !image_path.is_file() {
            self.unapproved.push(name.to_owned());
        } else {
            let expected_hash = fs::read_to_string(&hash_path)?;
            let expected_image = image::open(&image_path)?.into_rgba8();
            ensure!(
                expected_hash.trim_end() == hash(&expected_image),
                "{name}: approved PNG and hash do not match"
            );
            if expected_hash.trim_end() != actual_hash {
                self.changed.push(name.to_owned());
            }
        }
        println!("{name} {actual_hash}");
        Ok(())
    }

    /// Fails when any capture changed or has no approved image yet.
    pub(super) fn finish(self) -> Result<()> {
        let mut problems = Vec::new();
        if !self.changed.is_empty() {
            problems.push(format!("changed snapshots: {}", self.changed.join(", ")));
        }
        if !self.unapproved.is_empty() {
            problems.push(format!(
                "unapproved snapshots: {}",
                self.unapproved.join(", ")
            ));
        }
        ensure!(
            problems.is_empty(),
            "{}. Inspect {} before setting CROSSHOOK_UPDATE_SNAPSHOTS=1 on the reference host.",
            problems.join("; "),
            self.artifacts.display()
        );
        Ok(())
    }
}

fn hash(image: &RgbaImage) -> String {
    let mut hasher = Sha256::new();
    hasher.update(image.width().to_le_bytes());
    hasher.update(image.height().to_le_bytes());
    hasher.update(image.as_raw());
    format!("{:x}", hasher.finalize())
}

fn save_diff(
    name: &str,
    before: &RgbaImage,
    after: &RgbaImage,
    dir: &Path,
    label: &str,
) -> Result<()> {
    before.save(dir.join(format!("{name}.{label}.png")))?;
    let diff = RgbaImage::from_fn(
        before.width().max(after.width()),
        before.height().max(after.height()),
        |x, y| match (
            before.get_pixel_checked(x, y),
            after.get_pixel_checked(x, y),
        ) {
            (Some(a), Some(b)) if a == b => Rgba([a[0] / 4, a[1] / 4, a[2] / 4, 255]),
            _ => Rgba([255, 64, 192, 255]),
        },
    );
    diff.save(dir.join(format!("{name}.{label}-diff.png")))?;
    Ok(())
}
