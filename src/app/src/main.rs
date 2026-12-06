//! Entry point: hands the application to the kit.

mod application;
mod identity;
mod pane;
#[cfg(test)]
mod tests;

fn main() -> kit_app::eframe::Result {
    let argument = std::env::args_os().nth(1).map(std::path::PathBuf::from);
    kit_app::run(identity::IDENTITY, application::Tablion::new(argument))
}
