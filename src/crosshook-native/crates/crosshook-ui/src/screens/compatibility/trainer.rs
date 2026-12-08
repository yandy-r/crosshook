//! The Trainer reports tab (Classic `CompatibilityViewer`): the filters and the result cards.

use crosshook_view_model::compatibility::{Intent, Query, Rating, Results, Shown};
use crosshook_widgets::collapsible::CollapsibleSection;
use crosshook_widgets::focus::FocusLayer;
use crosshook_widgets::form::{Field, TextInput};
use crosshook_widgets::parts::{alert_line, observed, pill, status_line, text_line};
use crosshook_widgets::r#virtual::{ItemContext, VirtualList};
use crosshook_widgets::text::one_line;
use crosshook_widgets::theme::styles::{self, SurfaceKind, TextRole, Tone};
use crosshook_widgets::theme::Theme;
use gpui::{
    div, AnyElement, App, ElementId, Entity, InteractiveElement as _, IntoElement as _,
    ParentElement as _, StatefulInteractiveElement as _, Styled as _, Window,
};
use std::hash::{DefaultHasher, Hash as _, Hasher as _};

use super::header::Panel;
use super::CompatibilityScreen;

/// Height of the cards' viewport; the page scrolls around it.
const LIST_HEIGHT: f32 = 520.0;
/// Classic's results message when nothing is indexed (or nothing matches).
const EMPTY: &str = "No indexed community compatibility entries are available yet.";
const LOADING: &str = "Loading compatibility data...";

/// One filter field: its focus id and texts, and how it reads and edits the query.
struct FilterSpec {
    id: &'static str,
    label: &'static str,
    placeholder: &'static str,
    value: fn(&Query) -> &str,
    intent: fn(String) -> Intent,
}

const FILTERS: [FilterSpec; 3] = [
    FilterSpec {
        id: "compatibility.filter.game",
        label: "Game",
        placeholder: "Filter by game",
        value: |query| &query.game,
        intent: Intent::SetGame,
    },
    FilterSpec {
        id: "compatibility.filter.trainer",
        label: "Trainer",
        placeholder: "Filter by trainer",
        value: |query| &query.trainer,
        intent: Intent::SetTrainer,
    },
    FilterSpec {
        id: "compatibility.filter.platform",
        label: "Platform",
        placeholder: "Filter by platform",
        value: |query| &query.platform,
        intent: Intent::SetPlatform,
    },
];

/// The viewer: heading with the count, the Filters section and the Results section.
pub(super) fn viewer(
    screen: &Entity<CompatibilityScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let (count, filters_open, results_open) = {
        let view = screen.read(cx);
        (
            view.model.count_line(),
            view.filters_open,
            view.results_open,
        )
    };
    let filters = CollapsibleSection::new("compatibility.section.filters", "Filters")
        .expanded(filters_open)
        .on_toggle({
            let weak = screen.downgrade();
            move |open, _, cx| {
                _ = weak.update(cx, |screen, cx| {
                    screen.filters_open = open;
                    cx.notify();
                });
            }
        })
        .body({
            let screen = screen.clone();
            let theme = theme.clone();
            move |focus, window, cx| filter_fields(&screen, &theme, focus, window, cx)
        })
        .body_holds(|id| id.as_str().starts_with("compatibility.filter."))
        .build(focus, window, cx);
    let results = CollapsibleSection::new("compatibility.section.results", "Results")
        .expanded(results_open)
        .on_toggle({
            let weak = screen.downgrade();
            move |open, _, cx| {
                _ = weak.update(cx, |screen, cx| {
                    screen.results_open = open;
                    cx.notify();
                });
            }
        })
        .body({
            let screen = screen.clone();
            let theme = theme.clone();
            move |focus, window, cx| results_body(&screen, &theme, focus, window, cx)
        })
        .body_holds(|id| id.as_str() == "compatibility.cards")
        .build(focus, window, cx);
    div()
        .flex()
        .flex_col()
        .gap(theme.spacing(12.0))
        .child(
            Panel::new(
                "compatibility.viewer",
                "Trainer database",
                "Trainer compatibility database",
                "Filter community trainer reports by game, trainer, and platform while keeping \
                 loading, error, and empty states inline.",
            )
            .action(pill(
                theme,
                "compatibility.count",
                &count,
                Tone::Neutral,
                cx,
            ))
            .build(theme),
        )
        .child(section(theme, filters))
        .child(section(theme, results))
        .into_any_element()
}

fn section(theme: &Theme, content: AnyElement) -> AnyElement {
    styles::surface(theme, SurfaceKind::Panel)
        .apply(div())
        .child(content)
        .into_any_element()
}

fn filter_fields(
    screen: &Entity<CompatibilityScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let mut fields = Vec::new();
    for (spec, index) in FILTERS.iter().zip(0..) {
        let (input, suggestions, value) = {
            let view = screen.read(cx);
            let field = &view.filters[index];
            (
                field.input.clone(),
                field.suggestions.clone(),
                (spec.value)(view.model.query()).to_owned(),
            )
        };
        let weak = screen.downgrade();
        let intent = spec.intent;
        let control = TextInput::new(spec.id, &input, value)
            .label(spec.label)
            .placeholder(spec.placeholder)
            .suggestions(&suggestions)
            .on_change(move |text, _, cx| {
                _ = weak.update(cx, |screen, cx| screen.send(intent(text), cx));
            })
            .build(focus, window, cx);
        fields.push(
            div()
                .flex_1()
                .min_w(theme.scaled(200.0))
                .child(Field::new(spec.id, spec.label).child(control))
                .into_any_element(),
        );
    }
    div()
        .flex()
        .flex_wrap()
        .gap(theme.spacing(12.0))
        .children(fields)
        .into_any_element()
}

fn results_body(
    screen: &Entity<CompatibilityScreen>,
    theme: &Theme,
    focus: &mut FocusLayer,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let view = screen.read(cx);
    match view.model.results() {
        Results::Loading => message(
            theme,
            status_line(theme, "compatibility.loading", LOADING, cx),
        ),
        Results::Failed(error) => {
            let error = one_line(error, 240);
            message(theme, alert_line(theme, "compatibility.error", &error, cx))
        }
        Results::Empty => message(theme, status_line(theme, "compatibility.empty", EMPTY, cx)),
        Results::Cards => {
            let shown = view.model.shown().clone();
            let total = shown.len();
            let state = view.rows.clone();
            let render_theme = theme.clone();
            let list = VirtualList::new(
                "compatibility.cards",
                "Trainer compatibility reports",
                &state,
                move |ctx, _, cx| card(&shown, ctx, total, &render_theme, cx),
            )
            .build(focus, window, cx);
            div()
                .h(theme.scaled(LIST_HEIGHT))
                .child(list)
                .into_any_element()
        }
    }
}

/// An inline results message (Classic's `crosshook-compatibility-viewer__message`).
fn message(theme: &Theme, line: AnyElement) -> AnyElement {
    styles::surface(theme, SurfaceKind::Panel)
        .apply(div())
        .child(line)
        .into_any_element()
}

/// The badge tone of a rating, as Classic colours `crosshook-compatibility-badge--*`.
pub(super) fn rating_tone(rating: Rating) -> Tone {
    match rating {
        Rating::Unknown => Tone::Neutral,
        Rating::Broken => Tone::Danger,
        Rating::Partial => Tone::Warning,
        Rating::Working => Tone::Success,
        Rating::Platinum => Tone::Info,
    }
}

fn card(shown: &Shown, ctx: ItemContext, total: usize, theme: &Theme, cx: &App) -> AnyElement {
    let Some(report) = shown.get(ctx.index) else {
        return div().into_any_element();
    };
    let mut key = DefaultHasher::new();
    // The same report can appear twice (a repository on two branches), so the position is part of
    // the identity.
    (&report.id, ctx.index).hash(&mut key);
    let game = one_line(&report.game, 120);
    let trainer = one_line(&report.trainer_line(), 160);
    let rating = report.rating;
    // Empty chips and descriptions are not drawn (Classic's truthiness, also for text that
    // flattens to nothing).
    let tags: Vec<String> = report
        .platform_tags
        .iter()
        .map(|tag| one_line(tag, 40))
        .filter(|tag| !tag.is_empty())
        .collect();
    let meta: Vec<String> = [
        ("Game", &report.game_version),
        ("Proton", &report.proton_version),
        ("By", &report.author),
    ]
    .into_iter()
    .filter_map(|(label, value)| Some(format!("{label} {}", one_line(value.as_deref()?, 80))))
    .collect();
    let description = report
        .description
        .as_deref()
        .map(|text| one_line(text, 400))
        .filter(|text| !text.is_empty());
    let source = one_line(&report.source_line(), 200);
    // The label replaces what is inside the item for a screen reader, so it names all of it.
    let name = [format!("{game}, {trainer}, {}", rating.label())]
        .into_iter()
        .chain((!tags.is_empty()).then(|| format!("Platforms {}", tags.join(", "))))
        .chain(meta.iter().cloned())
        .chain(description.clone())
        .chain([source.clone()])
        .collect::<Vec<_>>()
        .join(". ");
    let tags = tags.iter().enumerate().map(|(position, tag)| {
        pill(
            theme,
            ("compatibility.tag", position),
            tag,
            Tone::Neutral,
            cx,
        )
    });
    let meta = meta.iter().enumerate().map(|(position, text)| {
        pill(
            theme,
            ("compatibility.meta", position),
            text,
            Tone::Neutral,
            cx,
        )
    });
    let card = styles::surface(theme, SurfaceKind::Inset)
        .apply(div())
        .id(ElementId::NamedInteger(
            "compatibility.card".into(),
            key.finish(),
        ))
        .debug_selector(move || format!("compatibility.card.{}", ctx.index))
        .role(gpui::Role::ListItem)
        .aria_label(name)
        .aria_position_in_set(ctx.index + 1)
        .aria_size_of_set(total)
        .w_full()
        .flex()
        .flex_col()
        .gap(theme.spacing(8.0))
        .p(theme.spacing(12.0))
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .justify_between()
                .gap(theme.spacing(8.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(theme.scaled(200.0))
                        .child(text_line(theme, TextRole::Heading, &game))
                        .child(text_line(theme, TextRole::Muted, &trainer)),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(theme.spacing(6.0))
                        .child(pill(
                            theme,
                            "compatibility.rating",
                            rating.label(),
                            rating_tone(rating),
                            cx,
                        ))
                        .children(tags),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(theme.spacing(6.0))
                .children(meta),
        )
        .children(description.map(|text| text_line(theme, TextRole::Body, &text)))
        .child(text_line(theme, TextRole::Muted, &source));
    // The gap between cards belongs to the measured row.
    div()
        .w_full()
        .pb(theme.spacing(8.0))
        .child(observed(card))
        .into_any_element()
}
