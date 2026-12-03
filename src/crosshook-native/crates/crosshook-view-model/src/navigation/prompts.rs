//! The controller prompt legend (YAN-813): which controller inputs the shell lists for the
//! current focus context, and what each one does there. Pure selector; the widget maps each
//! [`PromptButton`] to the pad's glyph, and the legend state is runtime-only.

/// A controller input the legend names, by its role rather than its label (the south face
/// button is A on Xbox and Cross on PlayStation).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PromptButton {
    /// The south face button (A).
    Confirm,
    /// The east face button (B).
    Back,
    /// The north face button (Y): the focused control's context menu.
    ContextMenu,
    /// LB and RB: the previous and next focus zone.
    Bumpers,
    /// LT and RT: the previous and next page.
    Triggers,
}

/// One legend entry: an input and what it does in this context.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prompt {
    /// The input.
    pub button: PromptButton,
    /// What it does, in a word or two ("Select", "Back").
    pub label: &'static str,
}

/// What the legend depends on. Gathered by the shell each frame; never stored.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PromptContext {
    /// A dialog, menu or other modal scope is open: only A and B act inside it.
    pub modal: bool,
    /// The focused control offers a context menu (Y opens it).
    pub context_menu: bool,
    /// The topmost modal declared sections LB/RB cycles (the wizard): the bumpers act inside
    /// it too, so the legend keeps them next to A and B.
    pub zone_cycling: bool,
}

/// The legend for `context`, in display order: A and B always; inside a sectioned modal
/// (the wizard) the bumpers join them; outside a modal the context-menu button when the
/// focused control has one, then the zone and page cycles.
pub fn prompt_legend(context: PromptContext) -> Vec<Prompt> {
    let mut prompts = vec![
        Prompt {
            button: PromptButton::Confirm,
            label: "Select",
        },
        Prompt {
            button: PromptButton::Back,
            label: if context.modal { "Close" } else { "Back" },
        },
    ];
    if context.modal {
        if context.zone_cycling {
            prompts.push(Prompt {
                button: PromptButton::Bumpers,
                label: "Switch area",
            });
        }
        return prompts;
    }
    if context.context_menu {
        prompts.push(Prompt {
            button: PromptButton::ContextMenu,
            label: "Options",
        });
    }
    prompts.extend([
        Prompt {
            button: PromptButton::Bumpers,
            label: "Switch area",
        },
        Prompt {
            button: PromptButton::Triggers,
            label: "Switch page",
        },
    ]);
    prompts
}

#[cfg(test)]
mod tests {
    use super::*;

    fn buttons(context: PromptContext) -> Vec<PromptButton> {
        prompt_legend(context).iter().map(|p| p.button).collect()
    }

    #[test]
    fn a_modal_lists_only_confirm_and_close() {
        for context_menu in [false, true] {
            let legend = prompt_legend(PromptContext {
                modal: true,
                context_menu,
                zone_cycling: false,
            });
            assert_eq!(
                legend,
                [
                    Prompt {
                        button: PromptButton::Confirm,
                        label: "Select"
                    },
                    Prompt {
                        button: PromptButton::Back,
                        label: "Close"
                    },
                ]
            );
        }
    }

    #[test]
    fn the_base_ui_lists_the_zone_and_page_cycles() {
        assert_eq!(
            buttons(PromptContext::default()),
            [
                PromptButton::Confirm,
                PromptButton::Back,
                PromptButton::Bumpers,
                PromptButton::Triggers,
            ]
        );
        assert_eq!(prompt_legend(PromptContext::default())[1].label, "Back");
    }

    #[test]
    fn a_sectioned_modal_keeps_the_bumpers() {
        assert_eq!(
            prompt_legend(PromptContext {
                modal: true,
                context_menu: false,
                zone_cycling: true,
            }),
            [
                Prompt {
                    button: PromptButton::Confirm,
                    label: "Select"
                },
                Prompt {
                    button: PromptButton::Back,
                    label: "Close"
                },
                Prompt {
                    button: PromptButton::Bumpers,
                    label: "Switch area"
                },
            ]
        );
    }

    #[test]
    fn the_context_menu_button_shows_only_where_a_menu_exists() {
        assert_eq!(
            buttons(PromptContext {
                modal: false,
                context_menu: true,
                zone_cycling: false,
            }),
            [
                PromptButton::Confirm,
                PromptButton::Back,
                PromptButton::ContextMenu,
                PromptButton::Bumpers,
                PromptButton::Triggers,
            ]
        );
    }

    #[test]
    fn every_label_is_short_and_unique_per_legend() {
        for modal in [false, true] {
            for context_menu in [false, true] {
                let legend = prompt_legend(PromptContext {
                    modal,
                    context_menu,
                    zone_cycling: modal,
                });
                for prompt in &legend {
                    assert!(!prompt.label.is_empty() && prompt.label.len() <= 12);
                }
                let mut labels: Vec<_> = legend.iter().map(|p| p.label).collect();
                labels.sort_unstable();
                labels.dedup();
                assert_eq!(labels.len(), legend.len());
            }
        }
    }
}
