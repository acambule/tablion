# CLAUDE.md

Tablion: Dateimanager für Linux (KDE/Wayland), in Rust (egui/eframe) auf dem Rust Crate Kit neu geschrieben. Die Python-Version liegt als Referenz in `tablion-legacy/` und wird nicht mehr geändert.

Plan und Architektur: [docs/feature-plan.md](docs/feature-plan.md), [docs/architektur.md](docs/architektur.md), kleinere offene Punkte: [docs/offene-punkte.md](docs/offene-punkte.md). Dort stehen die Regeln R1–R13; sie sind verbindlich.

## Aufbau

| Ordner | Inhalt |
| --- | --- |
| `src/` | Cargo-Workspace: `app/` (Tablion), `crates/` (fachliche Crates von Tablion), `kit/` (Kopie der Kit-Crates), `xtask/` |
| `docs/` | Plan und Architektur (Deutsch) |
| `spikes/` | Wegwerf-Prototypen, nicht Teil der Anwendung |
| `tablion-legacy/` | Python-Version, nur lesen |

Cargo läuft in `src/` (`cd src`). Die Build-Ausgabe liegt in `src/dist/`.

## Regeln

- **Allgemeiner Code gehört ins Kit-Projekt** (`../rust-crate-kit`, Ort in `src/.kit-library`), nicht nach `src/kit/`. Dort ändern, Version der Crate erhöhen, testen, dann hier `cargo xtask kit update` ausführen. `src/kit/` wird nie von Hand geändert.
- **Änderungen am Kit nur nach Absprache** mit dem Nutzer. Was "Tablion" im Namen oder in der Logik trägt, bleibt in `src/app/` und `src/crates/`.
- Nur Wayland. Remote ist Phase 10 und wird schrittweise besprochen; eigene Verbindungen zu Remote-Diensten und Office-Web sind nicht im Umfang.
- Was der Nutzer merkt, kommt in [CHANGELOG.md](CHANGELOG.md) und [CHANGELOG.en.md](CHANGELOG.en.md) unter die aktuelle Version (Hauptpunkte, wird in Tablion angezeigt).
- Lizenz EUPL-1.2; neue Abhängigkeiten müssen `cargo deny check licenses` bestehen.
- Kein I/O auf dem UI-Thread, keine Zeilennummern über Frames hinweg, nur die Operations-Engine verändert Dateien (R1, R2, R6). Clippy erzwingt das in `app/` (`clippy.toml`).
- Kein `unwrap`, `expect`, `panic!` oder ungeprüftes Indizieren im Produktivcode (R11).
- Kein Anzeigetext im Code: nur Katalogschlüssel in `en.json` und `de.json`.
- Tests schreiben nie in die Ordner des Nutzers (`Paths::default()` oder temporäre Ordner).
- Code und Kommentare Englisch, Dokumentation Deutsch.
- Menü, Ribbon, Kürzel und Statusleiste legen nur Kommando-IDs in eine Warteschlange.

## Version

Die Version von Tablion steht in `src/Cargo.toml` (`[workspace.package]`). Die Versionen der Kit-Crates sind davon unabhängig.

| Stelle | Wann |
| --- | --- |
| Dritte (1.0.**1**) | Bugfixes und kleinere Änderungen |
| Mittlere (1.**1**.0) | Neue Features oder größere Änderungen |
| Erste (**2**.0.0) | Nie automatisch, nur nach Absprache mit dem Nutzer. Sie ist eher ein „Marketing“-Wert, der sich aus vielen mittleren und kleinen Änderungen ergibt; auch Breaking Changes sprechen vermutlich dafür |

- Erhöht wird einmal je abgeschlossenem Änderungspaket, nicht je einzelner Änderung. Die höchste zutreffende Stelle zählt, die Stellen rechts davon werden 0.
- Zur neuen Version gehört ein neuer Abschnitt in beiden Changelogs, dazu in `packaging/tablion.spec` der Ersatzwert bei `Version:` und ein Eintrag unter `%changelog`.

## Prüfen

```sh
cd src
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check licenses bans sources
```
