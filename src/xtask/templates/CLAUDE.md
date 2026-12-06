# CLAUDE.md

{name}: Desktopanwendung in Rust (egui/eframe), angelegt aus dem Rust Crate Kit. Aufbau: `README.md`, Kit: `UEBERNAHME.md`.

## Regeln

- Alles Anwendungsspezifische gehört nach `app/`.
- `kit/` enthält Kopien aus der zentralen Crate-Bibliothek; ihr Ort steht in `.kit-library`. Vorhandene Crates von dort holen (`cargo xtask kit status|add|update`) statt neu zu schreiben. Änderungen an `kit/` gehören in die Bibliothek.
- Die Crates im Kit heißen `kit-*` und werden nicht umbenannt.
- Jede Schicht kennt nur die darunter; Verhalten liegt möglichst in Crates ohne UI.
- Kein Anzeigetext im Code: nur Katalogschlüssel, in `en.json` und `de.json`.
- Tests schreiben nie in die Ordner des Nutzers (`Paths::default()` oder temporäre Ordner).
- Menü, Ribbon, Kürzel und Statusleiste legen nur Kommando-IDs in eine Warteschlange.
- Code und Kommentare Englisch, Dokumentation Deutsch.
- Module kennen einander nicht; Gemeinsames (Arbeitsordner, Datei öffnen, Datei-Änderungen) läuft über `Context`.

## Prüfen

```sh
cargo test --workspace
cargo clippy --workspace --all-targets
cargo test -p app --features explorer,terminal
```
