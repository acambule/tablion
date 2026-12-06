//! Color themes: which one is active, applying it to egui, and handing its palette to the parts
//! of the shell in the shape they expect.

use std::path::Path;

use eframe::egui;
use kit_shell::{ActivityColors, DockColors, RibbonColors, StatusColors, TitleColors};
use kit_theme::{
    ChromePalette, Theme, ThemeKind, ThemeRegistry, luminance, mix, shade, themes_dir, visuals,
};

/// The themes that exist and the one in use.
pub(crate) struct Themes {
    registry: ThemeRegistry,
    current: String,
    palette: ChromePalette,
    /// The theme that egui was last set up with, so that this happens once per change.
    applied: Option<String>,
}

impl Themes {
    /// The built-in themes plus the files of the user's `themes` folder. Returns what could not be
    /// read. An unknown `name` gives the default theme.
    pub fn load(config_dir: Option<&Path>, name: &str) -> (Self, Vec<String>) {
        let (registry, problems) = ThemeRegistry::load(config_dir.map(themes_dir).as_deref());
        let theme = registry.get_or_default(name, ThemeKind::Dark);
        let current = theme.name.clone();
        let palette = ChromePalette::from_theme(theme);
        let themes = Self {
            registry,
            current,
            palette,
            applied: None,
        };
        (themes, problems)
    }

    pub fn names(&self) -> Vec<&str> {
        self.registry.names()
    }

    pub fn palette(&self) -> &ChromePalette {
        &self.palette
    }

    fn theme(&self) -> &Theme {
        self.registry
            .get(&self.current)
            .expect("the current theme is in the registry")
    }

    /// The name of the theme after the current one, wrapping around.
    pub fn next_name(&self) -> String {
        let names = self.names();
        let at = names.iter().position(|n| *n == self.current).unwrap_or(0);
        names[(at + 1) % names.len()].to_owned()
    }

    /// Makes a theme the current one; `false` if there is none of that name.
    pub fn select(&mut self, name: &str) -> bool {
        let Some(theme) = self.registry.get(name) else {
            return false;
        };
        self.current = theme.name.clone();
        self.palette = ChromePalette::from_theme(theme);
        true
    }

    /// Sets egui up with the current theme, if that has not happened yet.
    pub fn apply(&mut self, ctx: &egui::Context) {
        if self.applied.as_deref() != Some(self.current.as_str()) {
            ctx.set_visuals(visuals(self.theme()));
            self.applied = Some(self.current.clone());
        }
    }
}

pub(crate) fn title_colors(p: &ChromePalette) -> TitleColors {
    TitleColors {
        background: p.title_background,
        foreground: p.title_foreground,
        inactive_foreground: p.title_inactive_foreground,
    }
}

pub(crate) fn activity_colors(p: &ChromePalette) -> ActivityColors {
    ActivityColors {
        background: p.activity_bar_background,
        foreground: p.activity_bar_foreground,
        inactive: p.activity_bar_inactive,
        active_border: p.activity_bar_active_border,
    }
}

pub(crate) fn dock_colors(p: &ChromePalette) -> DockColors {
    DockColors {
        tab_bar: p.tab_bar_background,
        tab_active: p.tab_active_background,
        tab_hovered: p.tab_hover_background,
        text_active: p.tab_active_foreground,
        text_inactive: p.tab_inactive_foreground,
        body: p.panel_background,
        splitter: p.border,
        accent: p.tab_active_top,
    }
}

pub(crate) fn ribbon_colors(p: &ChromePalette) -> RibbonColors {
    // The ribbon is its own surface: its tab strip continues the title bar, and the body is a
    // step lighter (dark themes) or darker (light themes) than the workspace below it.
    let dark = luminance(p.panel_background) < 0.5;
    let body = shade(p.panel_background, if dark { 0.09 } else { -0.05 });
    RibbonColors {
        tab_bar: p.title_background,
        body,
        hover: shade(body, if dark { 0.08 } else { -0.07 }),
        checked: p.selection_background,
        accent: p.tab_active_top,
        text: p.tab_active_foreground,
        text_weak: p.tab_inactive_foreground,
        border: p.border,
        shadow: egui::Color32::from_black_alpha(if dark { 170 } else { 60 }),
        backdrop: p.panel_background,
    }
}

pub(crate) fn status_colors(p: &ChromePalette) -> StatusColors {
    StatusColors {
        background: p.status_background,
        // Plain items are a little calmer than active ones.
        text: mix(p.status_background, p.status_foreground, 0.8),
        text_active: p.status_foreground,
        hover: p.status_hover_background,
    }
}
