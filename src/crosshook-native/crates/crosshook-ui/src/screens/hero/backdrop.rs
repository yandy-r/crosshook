//! The background art behind the Hero Detail header: which art to show, its
//! pre-blurred texture, and the panel that draws it under a contrast-safe
//! scrim.
//!
//! [`resolve_hero_image`] picks the source: the profile's custom background,
//! the automatic background, then the Steam header art. All of it loads
//! through the screen's [`CoverArt`](crate::media::CoverArt), and a source is
//! only asked for once the one before it is known to be missing. The blur is
//! the shared [`BackdropCache`]; nothing here blurs while drawing. Textures
//! are runtime-only.

use std::sync::Arc;

use crosshook_view_model::hero::{
    resolve_hero_image, HeroImageInputs, ImageSource as HeroSource, Load,
};
use crosshook_view_model::profile::backdrop::{composite, contrast_ratio};
use crosshook_view_model::profile::editor::ArtKind;
use crosshook_widgets::theme::styles::{self, SurfaceKind};
use crosshook_widgets::theme::{ColorToken, Contrast, LengthToken, Theme};
use gpui::{
    div, App, Context, Div, InteractiveElement as _, IntoElement as _, ParentElement as _,
    RenderImage, Styled as _, Task,
};

use super::HeroScreen;
use crate::media::{Cover, CoverKey, CoverState, TextureSize};
use crate::theme::backdrop::scrim::{backdrop_surface, scrim_over, text_colour};
use crate::theme::backdrop::{BackdropCache, BackdropKey, BackdropState, BackdropTexture};

/// The decoded and blurred size, in device pixels, close to the art's 3:1
/// shape. The art is blurred, so one small texture serves every window size
/// and scale, and a resize loads nothing.
const TEXTURE: (u32, u32) = (768, 248);
/// Inset of the header's content inside the art panel, in logical pixels.
const PADDING: f32 = 16.0;
/// Text drawn directly on the art panel: title, profile line and Back, and
/// the eyebrow. The chips sit on their own opaque surface.
const TEXTS: [ColorToken; 3] = [
    ColorToken::Text,
    ColorToken::TextMuted,
    ColorToken::AccentStrong,
];

/// What the header shows behind its content.
#[derive(Clone)]
pub(super) enum HeaderArt {
    /// No art: the plain header.
    None,
    /// Art is on its way: a static surface of the panel's size.
    Loading,
    /// The pre-blurred art.
    Ready(Arc<BackdropTexture>),
}

/// The backdrop state of the open game.
pub(super) struct HeroBackdrop {
    /// `None` for a host without a blur cache: the header stays plain.
    cache: Option<BackdropCache>,
    /// The game the texture belongs to.
    game: Option<String>,
    /// The art the texture was made from.
    source: Option<CoverKey>,
    /// The game turned out to have no art: a reload draws the plain header
    /// until art is there, so the header does not jump.
    plain: bool,
    /// The texture shown or being blurred.
    key: Option<BackdropKey>,
    texture: Option<Arc<BackdropTexture>>,
    task: Option<Task<()>>,
}

impl HeroBackdrop {
    pub(super) fn new(cache: Option<BackdropCache>) -> Self {
        Self {
            cache,
            game: None,
            source: None,
            plain: false,
            key: None,
            texture: None,
            task: None,
        }
    }

    /// Forgets the shown art and any blur still running.
    fn reset(&mut self, cx: &mut App) {
        self.source = None;
        self.key = None;
        self.task = None;
        if let Some(texture) = self.texture.take() {
            drop_images([texture], cx);
        }
    }

    /// Replaces the shown texture.
    fn show(&mut self, texture: Option<Arc<BackdropTexture>>, cx: &mut App) {
        self.task = None;
        let old = std::mem::replace(&mut self.texture, texture);
        let shown = self.texture.as_ref();
        if let Some(old) = old.filter(|old| shown.is_none_or(|new| !Arc::ptr_eq(old, new))) {
            drop_images([old], cx);
        }
    }

    /// Takes every texture out of gpui's atlas (the screen is released).
    pub(super) fn release(&mut self, cx: &mut App) {
        self.reset(cx);
        if let Some(cache) = &self.cache {
            drop_images(cache.clear(), cx);
        }
    }
}

/// Drops the textures from gpui's atlas. Deferred: while a window draws it is
/// not in the app, and its atlas would be missed.
fn drop_images(textures: impl IntoIterator<Item = Arc<BackdropTexture>>, cx: &mut App) {
    let images: Vec<Arc<RenderImage>> = textures
        .into_iter()
        .map(|texture| texture.image().clone())
        .collect();
    if images.is_empty() {
        return;
    }
    cx.defer(move |cx| {
        for image in images {
            cx.drop_image(image, None);
        }
    });
}

/// One art source of the header, in [`resolve_hero_image`]'s terms.
#[derive(Default)]
struct Source {
    key: Option<CoverKey>,
    /// The decoded art and its content hash, once loaded.
    ready: Option<(String, Cover)>,
    loading: bool,
}

impl Source {
    fn as_input(&self) -> HeroSource<'_> {
        HeroSource {
            url: self.ready.as_ref().map(|(hash, _)| hash.as_str()),
            loading: self.loading,
        }
    }
}

impl HeroScreen {
    /// Asks for the header's art (`portrait` and the backdrop's sources) and
    /// returns what to draw now. The header calls it on every draw; unchanged
    /// keys start nothing.
    pub(super) fn sync_art(
        &mut self,
        app_id: &str,
        portrait: Option<CoverKey>,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> (Option<CoverState>, HeaderArt) {
        // High contrast puts an opaque scrim over art, so none is loaded.
        let enabled =
            self.backdrop.cache.is_some() && theme.options().contrast == Contrast::Standard;
        let game = self.vm.game().map(str::to_owned);
        if !enabled || self.backdrop.game != game {
            self.backdrop.reset(cx);
            self.backdrop.game = game;
            self.backdrop.plain = false;
        }

        // The custom path is known once the profile is; until then nothing is
        // fetched that it might replace.
        let (custom, profile_loading) = match self.vm.profile() {
            Some(Load::Ready(profile)) => (profile.custom_background_art_path.clone(), false),
            Some(Load::Failed(_)) => (String::new(), false),
            _ => (String::new(), true),
        };
        let size = TextureSize::new(TEXTURE.0, TEXTURE.1);
        let automatic = |kind| CoverKey::for_art(app_id, None, kind, size);
        let mut sources: [Source; 3] = if enabled && !profile_loading {
            let background = CoverKey::for_art(app_id, Some(&custom), ArtKind::Background, size);
            // A custom file that cannot be shown falls back to automatic art.
            let hero = (!custom.is_empty())
                .then(|| automatic(ArtKind::Background))
                .flatten();
            // The service's cover is the Steam header art.
            [background, hero, automatic(ArtKind::Cover)].map(|key| Source {
                key,
                ..Source::default()
            })
        } else {
            Default::default()
        };
        // Expect art while the profile loads only if some is likely: a game
        // known to have none must not flash the panel.
        if enabled && profile_loading {
            sources[0].loading = self.backdrop.texture.is_some()
                || self.covers.update(cx, |covers, _| {
                    [ArtKind::Background, ArtKind::Cover]
                        .into_iter()
                        .filter_map(automatic)
                        .any(|key| !matches!(covers.state(&key), CoverState::Missing))
                });
        }
        // Another profile's art goes as soon as this one's sources are known.
        let source = &self.backdrop.source;
        if !profile_loading && source.is_some() && sources.iter().all(|s| s.key != *source) {
            self.backdrop.reset(cx);
        }

        let portrait = self.covers.update(cx, |covers, cx| {
            let mut wanted: Vec<CoverKey> = portrait.iter().cloned().collect();
            for key in sources.iter().filter_map(|source| source.key.as_ref()) {
                wanted.push(key.clone());
                if !matches!(covers.state(key), CoverState::Missing) {
                    break;
                }
            }
            covers.want(wanted, cx);
            for source in &mut sources {
                let Some(key) = &source.key else { continue };
                match covers.state(key) {
                    CoverState::Ready(cover) => {
                        source.ready = Some((cover.hash.to_string(), cover));
                        break;
                    }
                    CoverState::Loading => {
                        source.loading = true;
                        break;
                    }
                    CoverState::Missing => {}
                }
            }
            portrait.map(|key| covers.state(&key))
        });
        if !enabled {
            return (portrait, HeaderArt::None);
        }

        let [background, hero, header] = &sources;
        let image = resolve_hero_image(&HeroImageInputs {
            custom_bg_path: Some(&custom),
            bg: background.as_input(),
            hero: hero.as_input(),
            header_image: header.as_input().url,
            meta_loading: header.loading,
        });
        let shown = image.url.and_then(|url| {
            sources.iter().find_map(|source| {
                let (hash, cover) = source.ready.as_ref()?;
                (hash == url).then_some((&source.key, hash, cover))
            })
        });
        match shown {
            Some((source, hash, cover)) => {
                self.backdrop.source.clone_from(source);
                self.request_backdrop(hash, cover, cx);
            }
            // A reload keeps the profile's art until the new one is here.
            None if image.show_skeleton => {}
            None => {
                self.backdrop.reset(cx);
                self.backdrop.plain = true;
            }
        }
        let loading = image.show_skeleton || self.backdrop.task.is_some();
        let art = match &self.backdrop.texture {
            Some(texture) => {
                self.backdrop.plain = false;
                HeaderArt::Ready(texture.clone())
            }
            None if loading && !self.backdrop.plain => HeaderArt::Loading,
            None => HeaderArt::None,
        };
        (portrait, art)
    }

    /// Shows the pre-blur of `cover`, from the cache or once it is ready.
    fn request_backdrop(&mut self, hash: &str, cover: &Cover, cx: &mut Context<Self>) {
        let Some(cache) = self.backdrop.cache.clone() else {
            return;
        };
        drop_images(cache.drain_retired(), cx);
        let key = BackdropKey::new(hash, TEXTURE.0, TEXTURE.1);
        if self.backdrop.key.as_ref() == Some(&key) {
            return;
        }
        self.backdrop.key = Some(key.clone());
        let lookup = cache.request_render(key.clone(), cover.image.clone());
        match lookup.state {
            BackdropState::Ready(texture) => self.backdrop.show(Some(texture), cx),
            BackdropState::Failed => self.backdrop.show(None, cx),
            BackdropState::Pending => {
                self.backdrop.task = Some(cx.spawn(async move |screen, cx| {
                    let state = lookup.settled().await;
                    screen
                        .update(cx, |screen, cx| screen.finish_backdrop(&key, state, cx))
                        .ok();
                }));
            }
        }
    }

    fn finish_backdrop(&mut self, key: &BackdropKey, state: BackdropState, cx: &mut Context<Self>) {
        if self.backdrop.key.as_ref() != Some(key) {
            return;
        }
        let texture = match state {
            BackdropState::Ready(texture) => Some(texture),
            BackdropState::Failed | BackdropState::Pending => None,
        };
        self.backdrop.show(texture, cx);
        cx.notify();
    }
}

/// The header's outer element: a plain box, or the art panel with the content
/// inset. The art is decorative and has no accessible node.
pub(super) fn panel(theme: &Theme, art: &HeaderArt, content: Div) -> Div {
    let radius = theme.length(LengthToken::RadiusMd);
    let content = match art {
        HeaderArt::None => return content,
        _ => content.relative().p(theme.spacing(PADDING)),
    };
    let surface = match art {
        HeaderArt::Ready(texture) => {
            let scrim = scrim_over(theme, texture.contrast_extremes(), weakest_text(theme));
            backdrop_surface("hero", Some(texture.image().clone()), &scrim, radius)
                .child(content)
                .into_any_element()
        }
        _ => div()
            .debug_selector(|| "hero.backdrop-loading".into())
            .rounded(radius)
            .bg(theme.color(ColorToken::Surface1))
            .child(content)
            .into_any_element(),
    };
    div().child(surface)
}

/// `chip` as it goes on the header: over art it gets the card's own surface,
/// so its tint and text look and contrast as they do without art.
pub(super) fn chip_on(theme: &Theme, art: &HeaderArt, chip: Div) -> Div {
    match art {
        HeaderArt::None => chip,
        _ => div()
            .rounded(theme.length(LengthToken::RadiusMd))
            .bg(styles::surface(theme, SurfaceKind::Card).background)
            .child(chip),
    }
}

/// The text of [`TEXTS`] with the least contrast on the scrim's base colour:
/// a scrim that keeps it readable keeps the others readable too. A translucent
/// text is measured as it is painted.
fn weakest_text(theme: &Theme) -> ColorToken {
    let (base, _) = text_colour(theme, ColorToken::Bg);
    let ratio = |token| {
        let (text, alpha) = text_colour(theme, token);
        contrast_ratio(composite(base, text, alpha), base)
    };
    TEXTS
        .into_iter()
        .min_by(|&a, &b| ratio(a).total_cmp(&ratio(b)))
        .unwrap_or(ColorToken::TextMuted)
}

#[cfg(test)]
mod tests {
    use crosshook_view_model::profile::backdrop::MIN_BODY_RATIO;

    use super::*;
    use crate::media::Rgb;

    /// Every text drawn on the panel stays at WCAG AA over any art, however
    /// bright, dark or mixed.
    #[test]
    fn header_text_is_readable_over_any_art() {
        let theme = Theme::default();
        let grey = |v| Rgb { r: v, g: v, b: v };
        let red = Rgb { r: 255, g: 0, b: 0 };
        for extremes in [
            (grey(0), grey(255)),
            (grey(255), grey(255)),
            (grey(0), grey(0)),
            (grey(90), grey(160)),
            (red, red),
        ] {
            let scrim = scrim_over(&theme, extremes, weakest_text(&theme));
            for art in [extremes.0, extremes.1] {
                let art = crate::theme::backdrop::scrim::to_vm(art);
                let ground = composite(art, scrim.scrim, scrim.alpha);
                for token in TEXTS {
                    let (text, alpha) = text_colour(&theme, token);
                    let ratio = contrast_ratio(composite(ground, text, alpha), ground);
                    assert!(
                        ratio >= MIN_BODY_RATIO,
                        "{token:?} over {art:?}: {ratio:.2}"
                    );
                }
            }
        }
    }

    /// Ordinary art stays visible: the scrim does not go opaque.
    #[test]
    fn the_scrim_lets_mid_tone_art_through() {
        let theme = Theme::default();
        let art = Rgb {
            r: 200,
            g: 160,
            b: 90,
        };
        let scrim = scrim_over(&theme, (art, art), weakest_text(&theme));
        assert!(scrim.alpha < 1.0, "{scrim:?}");
    }
}
