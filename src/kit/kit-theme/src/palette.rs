//! Chrome colors and egui visuals derived from a theme. What a theme does not define is computed
//! from its base colors, so even sparse themes look complete.

use egui::{Color32, Stroke, Visuals};

use crate::color::{luminance, mix, shade};
use crate::theme::{Theme, ThemeKind};

/// Opaque colors for the window chrome. Every field is always set: theme key first, then a
/// fallback derived from the base colors (see [`ChromePalette::from_theme`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChromePalette {
    /// Body / central panel background (`panel.background`).
    pub panel_background: Color32,
    /// Splitters and borders (`panel.border`).
    pub border: Color32,
    /// Selection / accent color (`focusBorder`).
    pub accent: Color32,
    /// Selected list row (`list.activeSelectionBackground`) and its text color.
    pub selection_background: Color32,
    pub selection_foreground: Color32,
    pub title_background: Color32,
    pub title_foreground: Color32,
    pub title_inactive_foreground: Color32,
    pub activity_bar_background: Color32,
    pub activity_bar_foreground: Color32,
    pub activity_bar_inactive: Color32,
    pub activity_bar_active_border: Color32,
    pub side_bar_background: Color32,
    pub side_bar_foreground: Color32,
    pub tab_bar_background: Color32,
    pub tab_active_background: Color32,
    pub tab_inactive_background: Color32,
    pub tab_hover_background: Color32,
    pub tab_active_foreground: Color32,
    pub tab_inactive_foreground: Color32,
    /// Accent line at the top of the active tab (`tab.activeBorderTop`).
    pub tab_active_top: Color32,
    pub status_background: Color32,
    pub status_foreground: Color32,
    pub status_hover_background: Color32,
    pub menu_background: Color32,
    pub menu_foreground: Color32,
}

/// `c` composited over `base` when it is translucent; opaque colors stay as they are.
fn flatten(base: Color32, c: Color32) -> Color32 {
    if c.a() == 255 {
        return c;
    }
    // `Color32` is premultiplied; mixing needs the straight color.
    let [r, g, b, a] = c.to_srgba_unmultiplied();
    mix(base, Color32::from_rgb(r, g, b), f32::from(a) / 255.0)
}

/// `preferred`, if it stands out clearly from `background`, otherwise black or white.
fn readable_on(background: Color32, preferred: Color32) -> Color32 {
    if (luminance(background) - luminance(preferred)).abs() >= 0.4 {
        preferred
    } else if luminance(background) > 0.5 {
        Color32::BLACK
    } else {
        Color32::WHITE
    }
}

impl ChromePalette {
    /// The chrome colors of a theme: the VS Code keys first, otherwise a derivation (mix or shade
    /// of the base colors `panel.background` and `foreground`). A background without a matching
    /// foreground gets a foreground that stays readable; translucent colors are flattened onto
    /// the surface they are drawn on.
    pub fn from_theme(theme: &Theme) -> Self {
        let dark = theme.kind == ThemeKind::Dark;
        let sign: f32 = if dark { 1.0 } else { -1.0 };
        let panel = flatten(Color32::BLACK, theme.background());
        let fg = flatten(panel, theme.foreground());
        // Looks up keys; translucent values are flattened onto `base`.
        let get = |keys: &[&str], base: Color32| theme.first_color(keys).map(|c| flatten(base, c));

        let border = get(&["panel.border", "contrastBorder", "sideBar.border"], panel)
            .unwrap_or_else(|| mix(panel, fg, 0.15));
        let accent = get(&["focusBorder"], panel).unwrap_or(if dark {
            Color32::from_rgb(0x4c, 0x9a, 0xff)
        } else {
            Color32::from_rgb(0x00, 0x5f, 0xb8)
        });
        let selection_background = get(
            &[
                "list.activeSelectionBackground",
                "editor.selectionBackground",
            ],
            panel,
        )
        .unwrap_or(if dark {
            Color32::from_rgb(0x26, 0x4f, 0x78)
        } else {
            Color32::from_rgb(0xcc, 0xe4, 0xff)
        });
        let selection_foreground = readable_on(
            selection_background,
            get(&["list.activeSelectionForeground"], selection_background).unwrap_or(fg),
        );

        let title_background = get(&["titleBar.activeBackground"], panel)
            .unwrap_or_else(|| shade(panel, if dark { -0.2 } else { -0.05 }));
        let title_foreground = get(&["titleBar.activeForeground"], title_background)
            .unwrap_or_else(|| readable_on(title_background, fg));
        let title_inactive_foreground = get(&["titleBar.inactiveForeground"], title_background)
            .unwrap_or_else(|| mix(title_background, title_foreground, 0.6));

        let side_bar_background =
            get(&["sideBar.background"], panel).unwrap_or_else(|| shade(panel, 0.04 * sign));
        let side_bar_foreground = get(&["sideBar.foreground"], side_bar_background)
            .unwrap_or_else(|| readable_on(side_bar_background, fg));

        let activity_bar_background = get(&["activityBar.background"], panel)
            .unwrap_or_else(|| shade(side_bar_background, 0.05 * sign));
        let activity_bar_foreground = get(&["activityBar.foreground"], activity_bar_background)
            .unwrap_or_else(|| readable_on(activity_bar_background, fg));
        let activity_bar_inactive =
            get(&["activityBar.inactiveForeground"], activity_bar_background)
                .unwrap_or_else(|| mix(activity_bar_background, activity_bar_foreground, 0.55));
        let activity_bar_active_border =
            get(&["activityBar.activeBorder"], activity_bar_background).unwrap_or(accent);

        let tab_bar_background = get(&["editorGroupHeader.tabsBackground"], panel)
            .unwrap_or_else(|| shade(panel, 0.03 * sign));
        let tab_active_background = get(&["tab.activeBackground"], panel).unwrap_or(panel);
        let tab_inactive_background =
            get(&["tab.inactiveBackground"], tab_bar_background).unwrap_or(tab_bar_background);
        let tab_hover_background = get(&["tab.hoverBackground"], tab_bar_background)
            .unwrap_or_else(|| mix(tab_bar_background, fg, 0.1));
        let tab_active_foreground = get(&["tab.activeForeground"], tab_active_background)
            .unwrap_or_else(|| readable_on(tab_active_background, fg));
        let tab_inactive_foreground = get(&["tab.inactiveForeground"], tab_inactive_background)
            .unwrap_or_else(|| {
                mix(
                    tab_inactive_background,
                    readable_on(tab_inactive_background, fg),
                    0.65,
                )
            });
        let tab_active_top = get(
            &["tab.activeBorderTop", "tab.activeBorder"],
            tab_active_background,
        )
        .unwrap_or(accent);

        let status_background =
            get(&["statusBar.background"], panel).unwrap_or_else(|| shade(panel, -0.12 * sign));
        let status_foreground = get(&["statusBar.foreground"], status_background)
            .unwrap_or_else(|| readable_on(status_background, fg));
        let status_hover_background = get(&["statusBarItem.hoverBackground"], status_background)
            .unwrap_or_else(|| mix(status_background, status_foreground, 0.15));

        let menu_background = get(&["menu.background", "editorWidget.background"], panel)
            .unwrap_or(side_bar_background);
        let menu_foreground = get(&["menu.foreground"], menu_background)
            .unwrap_or_else(|| readable_on(menu_background, fg));

        Self {
            panel_background: panel,
            border,
            accent,
            selection_background,
            selection_foreground,
            title_background,
            title_foreground,
            title_inactive_foreground,
            activity_bar_background,
            activity_bar_foreground,
            activity_bar_inactive,
            activity_bar_active_border,
            side_bar_background,
            side_bar_foreground,
            tab_bar_background,
            tab_active_background,
            tab_inactive_background,
            tab_hover_background,
            tab_active_foreground,
            tab_inactive_foreground,
            tab_active_top,
            status_background,
            status_foreground,
            status_hover_background,
            menu_background,
            menu_foreground,
        }
    }

    /// All fields with their names (for diagnostics and tests).
    pub fn fields(&self) -> [(&'static str, Color32); 26] {
        [
            ("panel_background", self.panel_background),
            ("border", self.border),
            ("accent", self.accent),
            ("selection_background", self.selection_background),
            ("selection_foreground", self.selection_foreground),
            ("title_background", self.title_background),
            ("title_foreground", self.title_foreground),
            ("title_inactive_foreground", self.title_inactive_foreground),
            ("activity_bar_background", self.activity_bar_background),
            ("activity_bar_foreground", self.activity_bar_foreground),
            ("activity_bar_inactive", self.activity_bar_inactive),
            (
                "activity_bar_active_border",
                self.activity_bar_active_border,
            ),
            ("side_bar_background", self.side_bar_background),
            ("side_bar_foreground", self.side_bar_foreground),
            ("tab_bar_background", self.tab_bar_background),
            ("tab_active_background", self.tab_active_background),
            ("tab_inactive_background", self.tab_inactive_background),
            ("tab_hover_background", self.tab_hover_background),
            ("tab_active_foreground", self.tab_active_foreground),
            ("tab_inactive_foreground", self.tab_inactive_foreground),
            ("tab_active_top", self.tab_active_top),
            ("status_background", self.status_background),
            ("status_foreground", self.status_foreground),
            ("status_hover_background", self.status_hover_background),
            ("menu_background", self.menu_background),
            ("menu_foreground", self.menu_foreground),
        ]
    }

    fn key() -> egui::Id {
        egui::Id::new("kit_chrome_palette")
    }

    /// Stores the colors for all parts of the UI that do not know the theme object.
    pub fn store(&self, ctx: &egui::Context) {
        let me = *self;
        ctx.data_mut(|d| d.insert_temp(Self::key(), me));
    }

    /// The stored colors, if any.
    pub fn load(ctx: &egui::Context) -> Option<Self> {
        ctx.data(|d| d.get_temp(Self::key()))
    }
}

/// egui visuals for the whole UI: base colors by light or dark, with the theme colors on top
/// (panels, menus, input fields, selection).
pub fn visuals(theme: &Theme) -> Visuals {
    let dark = theme.kind == ThemeKind::Dark;
    let mut v = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    let p = ChromePalette::from_theme(theme);
    let panel = p.panel_background;
    let fg = flatten(panel, theme.foreground());
    let input = theme.color("input.background").map_or_else(
        || shade(panel, if dark { -0.25 } else { -0.03 }),
        |c| flatten(panel, c),
    );
    let widget = theme
        .first_color(&["button.secondaryBackground"])
        .map(|c| flatten(panel, c))
        .unwrap_or_else(|| shade(panel, if dark { 0.12 } else { -0.06 }));
    let hover = theme
        .first_color(&["list.hoverBackground"])
        .map(|c| flatten(panel, c))
        .unwrap_or_else(|| shade(widget, if dark { 0.1 } else { -0.05 }));
    let active = p.selection_background;

    v.panel_fill = panel;
    v.window_fill = p.menu_background;
    v.extreme_bg_color = input;
    v.faint_bg_color = mix(panel, fg, 0.04);
    v.code_bg_color = mix(panel, fg, 0.08);
    v.window_stroke = Stroke::new(1.0, p.border);
    v.selection.bg_fill = p.selection_background;
    v.selection.stroke = Stroke::new(1.0, p.selection_foreground);
    if let Some(link) = theme.color("textLink.foreground") {
        v.hyperlink_color = link;
    }
    v.widgets.noninteractive.bg_fill = panel;
    v.widgets.noninteractive.weak_bg_fill = panel;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, fg);
    v.widgets.inactive.bg_fill = widget;
    v.widgets.inactive.weak_bg_fill = widget;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, fg);
    v.widgets.hovered.bg_fill = hover;
    v.widgets.hovered.weak_bg_fill = hover;
    v.widgets.hovered.fg_stroke = Stroke::new(1.5, shade(fg, if dark { 0.2 } else { -0.2 }));
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent);
    v.widgets.active.bg_fill = active;
    v.widgets.active.weak_bg_fill = active;
    v.widgets.active.fg_stroke = Stroke::new(2.0, p.selection_foreground);
    v.widgets.open.bg_fill = active;
    v.widgets.open.weak_bg_fill = active;
    v
}

/// Sets the text color of all widget states (labels, menus, buttons) to `color`.
pub fn tint_foreground(v: &mut Visuals, color: Color32) {
    v.override_text_color = Some(color);
    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.fg_stroke.color = color;
    }
}

#[cfg(test)]
#[path = "palette_tests.rs"]
mod tests;
