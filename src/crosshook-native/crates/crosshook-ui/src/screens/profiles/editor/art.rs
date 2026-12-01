//! Runtime art state for the editor: one bounded cover cache for the three
//! media previews and the cover backdrop, plus one watched pre-blur request.

use std::sync::Arc;

use crosshook_view_model::profile::editor::{
    ArtKind, EditorSection, LoadState, ProfileDraft, ProfileField,
};
use gpui::{App, AppContext as _, Context, Entity, RenderImage, Task, Window};

use super::ProfileEditorView;
use crate::bridge::{ProfileEditorArtHost, ProfileEditorIntent};
use crate::media::{CoverArt, CoverKey, CoverState, Rgb, TextureSize};
use crate::theme::backdrop::{BackdropCache, BackdropKey, BackdropState, BackdropTexture};

const BACKDROP_HEIGHT: f32 = 64.0;
const BACKDROP_WIDTH_STEP: f32 = 256.0;
const COVER_PREVIEW: (f32, f32) = (220.0, 103.0);
const PORTRAIT_PREVIEW: (f32, f32) = (96.0, 144.0);
const BACKGROUND_PREVIEW: (f32, f32) = (240.0, 80.0);

/// Art owned by one editor view. Textures and the pre-blur cache are
/// runtime-only; no path or colour is persisted outside the profile draft.
pub(super) struct EditorArt {
    pub(super) covers: Entity<CoverArt>,
    backdrop: BackdropCache,
    backdrop_key: Option<BackdropKey>,
    backdrop_texture: Option<Arc<BackdropTexture>>,
    backdrop_task: Option<Task<()>>,
    dominant: Option<Rgb>,
    /// Last art inputs eligible for I/O. Editing text alone never changes it;
    /// blur, load, import and Clear refresh it through `art_refresh`.
    draft: ProfileDraft,
}

impl EditorArt {
    pub(super) fn new(host: ProfileEditorArtHost, cx: &mut Context<ProfileEditorView>) -> Self {
        let covers = cx.new(|cx| CoverArt::new(host.covers, cx));
        Self {
            covers,
            backdrop: host.backdrop,
            backdrop_key: None,
            backdrop_texture: None,
            backdrop_task: None,
            dominant: None,
            draft: ProfileDraft::default(),
        }
    }

    fn drop_backdrop(&mut self, cx: &mut App) {
        if let Some(texture) = self.backdrop_texture.take() {
            cx.drop_image(texture.image().clone(), None);
        }
        self.backdrop_key = None;
        self.backdrop_task = None;
        self.dominant = None;
    }

    fn drain_backdrops(&self, cx: &mut App) {
        for texture in self.backdrop.drain_retired() {
            cx.drop_image(texture.image().clone(), None);
        }
    }

    fn clear_backdrops(&mut self, cx: &mut App) {
        let mut textures = self.backdrop.clear();
        if let Some(current) = self.backdrop_texture.take() {
            if !textures.iter().any(|old| Arc::ptr_eq(old, &current)) {
                textures.push(current);
            }
        }
        for texture in textures {
            cx.drop_image(texture.image().clone(), None);
        }
        self.backdrop_key = None;
        self.backdrop_task = None;
        self.dominant = None;
    }
}

impl ProfileEditorView {
    /// Service answers do not pass through `send`; the dispatcher's observe
    /// hook uses this transition to catch every newly loaded profile.
    pub(super) fn observe_art_load(&mut self) {
        let load = self.editor.load_state().clone();
        if load == LoadState::Ready && self.art_load_state != LoadState::Ready {
            self.art_refresh = true;
        }
        self.art_load_state = load;
    }

    /// Marks when art inputs may start I/O. Ordinary SetText edits are
    /// deliberately absent: previews refresh on blur, load/import, or Clear.
    pub(super) fn note_art_intent(&mut self, intent: &ProfileEditorIntent) {
        use ProfileEditorIntent as I;
        self.art_refresh |= match intent {
            I::Open(_) | I::Loaded { .. } | I::SetLaunchMethod(_) | I::ApplyAutoPopulate(_) => true,
            I::ArtImported { .. } => true,
            I::SetText { field, value } => field.art_kind().is_some() && value.trim().is_empty(),
            I::Blur(field) => {
                field.art_kind().is_some()
                    || matches!(
                        field,
                        ProfileField::SteamAppId | ProfileField::RuntimeSteamAppId
                    )
            }
            _ => false,
        };
    }

    /// Reconciles the wanted set whenever the editor draws. `CoverArt::want`
    /// de-duplicates unchanged keys, so this is not a polling load loop.
    pub(super) fn sync_art(&mut self, window: &Window, cx: &mut Context<Self>) {
        let Some(art) = self.art.as_mut() else {
            return;
        };
        art.drain_backdrops(cx);
        if self.art_refresh {
            art.draft = self.editor.draft().clone();
            self.art_refresh = false;
        }
        let scale = window.scale_factor();
        let viewport_width = quantized_backdrop_width(f32::from(window.viewport_size().width));
        let backdrop_size = TextureSize::from_layout(viewport_width, BACKDROP_HEIGHT, scale);
        let draft = &art.draft;
        let backdrop_key = if self.editor.is_open() {
            CoverKey::for_art(
                draft.runtime.art_app_id(),
                Some(&draft.media.cover_art_path),
                ArtKind::Cover,
                backdrop_size,
            )
        } else {
            None
        };
        let mut wanted = Vec::new();
        if let Some(key) = backdrop_key.as_ref() {
            wanted.push(key.clone());
        }
        if self.editor.is_open() && self.editor.section() == EditorSection::Media {
            for (field, kind) in [
                (ProfileField::CoverArtPath, ArtKind::Cover),
                (ProfileField::PortraitArtPath, ArtKind::Portrait),
                (ProfileField::BackgroundArtPath, ArtKind::Background),
            ] {
                if let Some(key) = Self::art_key_for(field, kind, scale, draft) {
                    wanted.push(key);
                }
            }
        }
        art.covers.update(cx, |covers, cx| covers.want(wanted, cx));

        let mut loading = false;
        let ready = backdrop_key.and_then(|key| {
            art.covers.update(cx, |covers, _| match covers.state(&key) {
                CoverState::Ready(cover) => Some((key, cover)),
                CoverState::Loading => {
                    loading = true;
                    None
                }
                CoverState::Missing => None,
            })
        });
        let Some((cover_key, cover)) = ready else {
            // Keep the previous tint only during a real load. A missing file
            // or no wanted key must never leave stale art on screen.
            if !loading {
                art.drop_backdrop(cx);
            }
            return;
        };
        art.dominant = cover.colour;
        let key = BackdropKey::new(
            cover.hash.to_string(),
            cover_key.size.width(),
            cover_key.size.height(),
        );
        if art.backdrop_key.as_ref() == Some(&key) {
            return;
        }
        art.drop_backdrop(cx);
        art.dominant = cover.colour;
        art.backdrop_key = Some(key.clone());
        let lookup = art
            .backdrop
            .request_render(key.clone(), cover.image.clone());
        let mut updates = lookup.updates;
        art.backdrop_task = Some(cx.spawn(async move |view, cx| {
            let state = loop {
                let state = updates.borrow_and_update().clone();
                if !matches!(state, BackdropState::Pending) {
                    break state;
                }
                if updates.changed().await.is_err() {
                    break BackdropState::Failed;
                }
            };
            view.update(cx, |view, cx| view.finish_backdrop(key, state, cx))
                .ok();
        }));
    }

    fn art_key_for(
        field: ProfileField,
        kind: ArtKind,
        scale: f32,
        draft: &ProfileDraft,
    ) -> Option<CoverKey> {
        let path = draft.text(field)?;
        let size = preview_size(kind, scale);
        CoverKey::for_art(draft.runtime.art_app_id(), Some(path), kind, size)
    }

    pub(super) fn preview_state(
        &mut self,
        field: ProfileField,
        kind: ArtKind,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<CoverState> {
        let key = Self::art_key_for(field, kind, scale, &self.art.as_ref()?.draft)?;
        self.art
            .as_mut()
            .map(|art| art.covers.update(cx, |covers, _| covers.state(&key)))
    }

    fn finish_backdrop(&mut self, key: BackdropKey, state: BackdropState, cx: &mut Context<Self>) {
        let Some(art) = self.art.as_mut() else {
            return;
        };
        if art.backdrop_key.as_ref() != Some(&key) {
            return;
        }
        art.backdrop_task = None;
        match state {
            BackdropState::Ready(texture) => {
                if let Some(old) = art.backdrop_texture.replace(texture) {
                    cx.drop_image(old.image().clone(), None);
                }
            }
            BackdropState::Failed => {
                if let Some(old) = art.backdrop_texture.take() {
                    cx.drop_image(old.image().clone(), None);
                }
            }
            BackdropState::Pending => return,
        }
        cx.notify();
    }

    pub(super) fn backdrop_colour(&self) -> Option<Rgb> {
        self.art.as_ref().and_then(|art| art.dominant)
    }

    pub(super) fn backdrop_image(&self) -> Option<Arc<RenderImage>> {
        self.art
            .as_ref()
            .and_then(|art| art.backdrop_texture.as_ref())
            .map(|texture| texture.image().clone())
    }

    pub(super) fn backdrop_extremes(&self) -> Option<(Rgb, Rgb)> {
        self.art
            .as_ref()
            .and_then(|art| art.backdrop_texture.as_ref())
            .map(|texture| texture.contrast_extremes())
    }

    pub(super) fn invalidate_art(&mut self, cx: &mut Context<Self>) {
        // ArtChanged arrives through the reducer, not `send`; always adopt the
        // just-imported or persisted draft before rebuilding the wanted set.
        self.art_refresh = true;
        if let Some(art) = self.art.as_mut() {
            art.covers.update(cx, CoverArt::invalidate_all);
            art.clear_backdrops(cx);
        }
    }

    pub(super) fn release_art(&mut self, cx: &mut App) {
        if let Some(art) = self.art.as_mut() {
            art.clear_backdrops(cx);
        }
    }
}

pub(super) fn quantized_backdrop_width(width: f32) -> f32 {
    let width = if width.is_finite() && width > 0.0 {
        width
    } else {
        1.0
    };
    (width / BACKDROP_WIDTH_STEP).ceil() * BACKDROP_WIDTH_STEP
}

pub(super) fn preview_dimensions(kind: ArtKind) -> (f32, f32) {
    match kind {
        ArtKind::Cover => COVER_PREVIEW,
        ArtKind::Portrait => PORTRAIT_PREVIEW,
        ArtKind::Background => BACKGROUND_PREVIEW,
    }
}

fn preview_size(kind: ArtKind, scale: f32) -> TextureSize {
    let (width, height) = preview_dimensions(kind);
    TextureSize::from_layout(width, height, scale)
}

#[cfg(test)]
mod tests {
    use super::quantized_backdrop_width;

    #[test]
    fn backdrop_width_reuses_256_pixel_buckets() {
        assert_eq!(quantized_backdrop_width(127.0), 256.0);
        assert_eq!(quantized_backdrop_width(256.0), 256.0);
        assert_eq!(quantized_backdrop_width(257.0), 512.0);
        assert_eq!(quantized_backdrop_width(f32::NAN), 256.0);
    }
}
