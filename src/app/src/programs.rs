//! The page "External programs" of the settings: which program does what (archives, file
//! dialogs), the command of each program, and programs of the user's own. The page only shows
//! and collects: it hands back [`Change`]s, and the application edits the configuration, saves
//! it on a task and looks again at what is installed.

use std::collections::BTreeMap;

use kit_app::egui::{self, RichText};
use kit_app::{t, tf};
use tablion_core::tools::{Config, Origin, ProviderInfo, Resolution, Tools};
use tablion_core::tools_setup::{self, FUNCTIONS};

/// What the user asked for on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Which provider serves a function; `None` is "the first one that is installed".
    Choose {
        function: String,
        provider: Option<String>,
    },
    /// The command of a provider for a function, as the words of a valid command; `None` takes it
    /// away.
    Command {
        provider: String,
        function: String,
        words: Option<Vec<String>>,
    },
    /// The program a provider needs.
    Program { provider: String, program: String },
    /// A new provider of the user.
    Add { name: String, program: String },
    /// Everything the user changed about a provider is taken back, or a provider of theirs goes.
    Reset(String),
    /// Everything is back to what Tablion brings.
    ResetAll,
}

/// The state of the page between frames.
#[derive(Default)]
pub struct Page {
    /// Which programs are installed, as the last look found.
    installed: BTreeMap<String, bool>,
    /// The commands as typed, while they are being edited.
    drafts: BTreeMap<(String, String), String>,
    programs: BTreeMap<String, String>,
    new_name: String,
    new_program: String,
}

impl Page {
    pub fn set_installed(&mut self, installed: BTreeMap<String, bool>) {
        self.installed = installed;
    }

    /// What was typed is dropped, so that the fields show what the configuration says.
    pub fn forget_drafts(&mut self) {
        self.drafts.clear();
        self.programs.clear();
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, tools: &Tools, config: &Config) -> Vec<Change> {
        let mut changes = Vec::new();
        ui.add(egui::Label::new(RichText::new(t("programs.hint")).weak()).wrap());
        ui.add_space(8.0);
        for group in ["archive", "dialog"] {
            ui.label(RichText::new(t(&format!("programs.group.{group}"))).strong());
            for function in FUNCTIONS
                .iter()
                .filter(|f| tools_setup::group_of(f) == group)
            {
                self.chooser(ui, tools, function, &mut changes);
            }
            ui.add_space(10.0);
        }
        ui.separator();
        ui.label(RichText::new(t("programs.providers")).strong());
        for info in tools.registry().providers() {
            self.provider(ui, tools, config, info, &mut changes);
        }
        ui.add_space(8.0);
        ui.label(RichText::new(t("programs.add")).strong());
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.new_name)
                    .hint_text(t("programs.add.name"))
                    .desired_width(140.0),
            );
            ui.add(
                egui::TextEdit::singleline(&mut self.new_program)
                    .hint_text(t("programs.add.program"))
                    .desired_width(140.0),
            );
            let ready = !self.new_name.trim().is_empty() && !self.new_program.trim().is_empty();
            if ui
                .add_enabled(ready, kit_app::push_button(t("programs.add.button")))
                .clicked()
            {
                changes.push(Change::Add {
                    name: std::mem::take(&mut self.new_name),
                    program: std::mem::take(&mut self.new_program),
                });
            }
        });
        ui.add_space(10.0);
        if ui
            .add(kit_app::push_button(t("programs.reset_all")))
            .clicked()
        {
            changes.push(Change::ResetAll);
        }
        changes
    }

    fn is_installed(&self, program: &str) -> bool {
        self.installed.get(program).copied().unwrap_or(false)
    }

    /// One function: the provider that serves it.
    fn chooser(&self, ui: &mut egui::Ui, tools: &Tools, function: &str, out: &mut Vec<Change>) {
        let registry = tools.registry();
        let chosen = registry.choice(function).map(str::to_owned);
        let name_of = |id: &str| {
            registry
                .providers()
                .iter()
                .find(|p| p.provider.id == id)
                .map(|p| {
                    if p.provider.name.is_empty() {
                        p.provider.id.clone()
                    } else {
                        p.provider.name.clone()
                    }
                })
                .unwrap_or_else(|| id.to_owned())
        };
        ui.horizontal(|ui| {
            ui.add_sized(
                [190.0, 20.0],
                egui::Label::new(t(&format!("command.{function}"))),
            );
            let shown = chosen
                .as_deref()
                .map_or_else(|| t("programs.automatic").to_owned(), name_of);
            egui::ComboBox::from_id_salt(("programs.choice", function))
                .selected_text(shown)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(chosen.is_none(), t("programs.automatic"))
                        .clicked()
                    {
                        out.push(Change::Choose {
                            function: function.to_owned(),
                            provider: None,
                        });
                    }
                    for info in registry.offering(function) {
                        let id = &info.provider.id;
                        let mark = if self.is_installed(&info.provider.program) {
                            ""
                        } else {
                            " ⚠"
                        };
                        let label = format!("{}{mark}", name_of(id));
                        if ui
                            .selectable_label(chosen.as_deref() == Some(id.as_str()), label)
                            .clicked()
                        {
                            out.push(Change::Choose {
                                function: function.to_owned(),
                                provider: Some(id.clone()),
                            });
                        }
                    }
                });
            let who = tools
                .registry()
                .resolve(function, &|p| self.is_installed(p));
            ui.label(
                RichText::new(match who {
                    Resolution::Ready(_) => t("programs.ready"),
                    Resolution::NotInstalled { .. } => t("programs.not_installed"),
                    Resolution::NoProvider => t("programs.nobody"),
                })
                .weak(),
            );
        });
    }

    /// One provider: its program, its state and its commands.
    fn provider(
        &mut self,
        ui: &mut egui::Ui,
        _tools: &Tools,
        config: &Config,
        info: &ProviderInfo,
        out: &mut Vec<Change>,
    ) {
        let provider = &info.provider;
        let title = if provider.name.is_empty() {
            provider.id.clone()
        } else {
            provider.name.clone()
        };
        let origin = match info.origin {
            Origin::Builtin => t("programs.origin.builtin"),
            Origin::Changed => t("programs.origin.changed"),
            Origin::Custom => t("programs.origin.custom"),
        };
        egui::CollapsingHeader::new(format!("{title} — {origin}"))
            .id_salt(("programs.provider", &provider.id))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(t("programs.program"));
                    let key = provider.id.clone();
                    let text = self
                        .programs
                        .entry(key)
                        .or_insert_with(|| provider.program.clone());
                    let shown = ui.add(egui::TextEdit::singleline(text).desired_width(200.0));
                    if shown.changed() && !text.trim().is_empty() {
                        out.push(Change::Program {
                            provider: provider.id.clone(),
                            program: text.trim().to_owned(),
                        });
                    }
                    let ok = self.installed.get(&provider.program).copied();
                    ui.label(
                        RichText::new(match ok {
                            Some(true) => t("programs.installed"),
                            Some(false) => t("programs.missing"),
                            None => "…",
                        })
                        .weak(),
                    );
                });
                let custom = info.origin == Origin::Custom;
                for function in FUNCTIONS {
                    let words = provider.commands.get(function);
                    if words.is_none() && !custom {
                        continue;
                    }
                    self.command_row(ui, &provider.id, function, words, custom, out);
                }
                let touched = info.origin != Origin::Builtin
                    && config.providers.iter().any(|p| p.id == provider.id);
                if touched {
                    let label = if custom {
                        t("programs.remove")
                    } else {
                        t("programs.reset_one")
                    };
                    if ui.add(kit_app::push_button(label)).clicked() {
                        out.push(Change::Reset(provider.id.clone()));
                    }
                }
            });
    }

    fn command_row(
        &mut self,
        ui: &mut egui::Ui,
        provider: &str,
        function: &str,
        words: Option<&Vec<String>>,
        custom: bool,
        out: &mut Vec<Change>,
    ) {
        ui.label(t(&format!("command.{function}")));
        let key = (provider.to_owned(), function.to_owned());
        let text = self.drafts.entry(key).or_insert_with(|| {
            words
                .map(|w| tools_setup::join_command(w))
                .unwrap_or_default()
        });
        let edit = ui.add(
            egui::TextEdit::singleline(text)
                .desired_width(f32::INFINITY)
                .font(egui::TextStyle::Monospace),
        );
        let parsed = tools_setup::parse_command(text);
        let problem = match &parsed {
            None if text.trim().is_empty() && custom => None,
            None => Some(t("programs.bad.empty_or_quote").to_owned()),
            Some(w) => tools_setup::check(w)
                .err()
                .map(|e| tf("programs.bad.command", &[("reason", &e.to_string())])),
        };
        match &problem {
            Some(message) => {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            None if edit.changed() => out.push(Change::Command {
                provider: provider.to_owned(),
                function: function.to_owned(),
                words: parsed,
            }),
            None => {}
        }
        ui.add_space(4.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draw(page: &mut Page, tools: &Tools, config: &Config) -> Vec<Change> {
        let ctx = egui::Context::default();
        let mut changes = Vec::new();
        for _ in 0..2 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                changes = page.ui(ui, tools, config);
            });
            output.textures_delta.clear();
        }
        changes
    }

    #[test]
    fn the_page_is_drawn_for_the_built_in_programs_and_one_of_the_users_without_asking_for_changes()
    {
        let mut config = Config::default();
        let builtin = tablion_core::tools::builtin_providers();
        let id = tablion_core::tools_setup::add_provider(&mut config, &builtin, "Mine", "mine")
            .expect("a provider is added");
        tablion_core::tools_setup::set_command(
            &mut config,
            &builtin,
            &id,
            tablion_core::tools::COMPRESS,
            Some(vec!["mine".into(), "{files}".into()]),
        );
        let tools = Tools::with_path(&config, "".into());
        let mut page = Page::default();
        page.set_installed(tools.installed_programs());
        assert!(draw(&mut page, &tools, &config).is_empty());
    }
}
