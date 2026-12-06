//! Entry point: hands the application to the kit.

mod application;
mod identity;
#[cfg(test)]
mod tests;

fn main() -> kit_app::eframe::Result {
    kit_app::run(identity::IDENTITY, application::Tablion::default())
}
