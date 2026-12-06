use kit_i18n::{Language, t_in};
use kit_keymap::CommandInfo;

/// What a command is: its id, its category and whether it is a switch.
///
/// The id has the form `<area>.<name>` (`app.save`, `report.export`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CommandDef {
    pub id: &'static str,
    /// Groups commands in the command palette and decides the menu a command belongs to.
    pub category: &'static str,
    /// A switch has a checked state shown as a check mark (see [`CommandState`]).
    pub toggle: bool,
}

impl CommandDef {
    pub const fn new(id: &'static str, category: &'static str) -> Self {
        Self {
            id,
            category,
            toggle: false,
        }
    }

    /// The same command, as a switch.
    pub const fn toggle(mut self) -> Self {
        self.toggle = true;
        self
    }

    /// The catalog key of the title.
    pub fn title_key(&self) -> String {
        format!("command.{}", self.id)
    }

    /// The catalog key of the category.
    pub fn category_key(&self) -> String {
        format!("category.{}", self.category)
    }

    /// The title in a language.
    pub fn title_in(&self, language: Language) -> String {
        t_in(language, &self.title_key()).to_owned()
    }

    /// The title in the current language.
    pub fn title(&self) -> String {
        self.title_in(kit_i18n::language())
    }

    /// The category in a language.
    pub fn category_title_in(&self, language: Language) -> String {
        t_in(language, &self.category_key()).to_owned()
    }
}

const fn def(id: &'static str, category: &'static str) -> CommandDef {
    CommandDef::new(id, category)
}

/// The commands every application has. The application adds its own with [`Registry::register`].
pub const CORE: &[CommandDef] = &[
    def("app.new", "file"),
    def("app.open", "file"),
    def("app.save", "file"),
    def("app.saveAs", "file"),
    def("app.saveAll", "file"),
    def("app.closeTab", "file"),
    def("app.closeAllTabs", "file"),
    def("app.settings", "file"),
    def("app.quit", "file"),
    def("app.undo", "edit"),
    def("app.redo", "edit"),
    def("app.nextTab", "view"),
    def("app.previousTab", "view"),
    def("app.toggleSidebar", "view").toggle(),
    def("app.toggleBottomPanel", "view").toggle(),
    def("app.toggleActivityBar", "view").toggle(),
    def("app.moveActivityBar", "view"),
    def("app.toggleStatusBar", "view").toggle(),
    def("app.switchLanguage", "view"),
    def("app.switchTheme", "view"),
    def("app.toggleRibbon", "view").toggle(),
    def("app.toggleFullscreen", "view").toggle(),
    def("app.showWelcome", "help"),
    def("app.showShortcuts", "help"),
    def("app.about", "help"),
];

/// The known commands. Features add theirs with [`Registry::register`].
#[derive(Clone, Debug, Default)]
pub struct Registry {
    defs: Vec<CommandDef>,
}

impl Registry {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// A registry with the [`CORE`] commands.
    pub fn core() -> Self {
        let mut registry = Self::new();
        registry.register(CORE);
        registry
    }

    /// Adds commands; one with a known id replaces the earlier one.
    pub fn register(&mut self, defs: &[CommandDef]) {
        for def in defs {
            match self.defs.iter_mut().find(|d| d.id == def.id) {
                Some(existing) => *existing = *def,
                None => self.defs.push(*def),
            }
        }
    }

    pub fn get(&self, id: &str) -> Option<&CommandDef> {
        self.defs.iter().find(|d| d.id == id)
    }

    pub fn contains(&self, id: &str) -> bool {
        self.get(id).is_some()
    }

    /// All commands in the order of registration.
    pub fn all(&self) -> &[CommandDef] {
        &self.defs
    }

    /// The commands of a category in the order of registration.
    pub fn in_category<'a>(&'a self, category: &'a str) -> impl Iterator<Item = &'a CommandDef> {
        self.defs.iter().filter(move |d| d.category == category)
    }

    /// Title and category of every command in a language, for the shortcut overview and the
    /// command palette.
    pub fn infos_in(&self, language: Language) -> Vec<CommandInfo> {
        self.defs
            .iter()
            .map(|d| CommandInfo {
                id: d.id.to_owned(),
                title: d.title_in(language),
                category: d.category_title_in(language),
            })
            .collect()
    }

    /// [`Registry::infos_in`] for the current language.
    pub fn infos(&self) -> Vec<CommandInfo> {
        self.infos_in(kit_i18n::language())
    }
}

/// What the application says about a command right now; menu and ribbon use it to grey out
/// entries and to draw check marks.
pub trait CommandState {
    /// Can the command run now? Commands are enabled unless the application says otherwise.
    fn enabled(&self, _id: &str) -> bool {
        true
    }

    /// The check mark of a switch; `None` for a command that is not a switch.
    fn checked(&self, _id: &str) -> Option<bool> {
        None
    }
}

/// Commands asked for since the last frame, in order. Menu, ribbon, key bindings and the command
/// palette push; the application drains and executes.
#[derive(Clone, Debug, Default)]
pub struct CommandQueue {
    pending: Vec<String>,
}

impl CommandQueue {
    pub fn push(&mut self, id: impl Into<String>) {
        self.pending.push(id.into());
    }

    /// Takes all pending commands, oldest first.
    pub fn drain(&mut self) -> Vec<String> {
        std::mem::take(&mut self.pending)
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}
