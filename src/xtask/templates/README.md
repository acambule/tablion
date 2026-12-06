# {name}

Desktop-Anwendung in Rust (egui/eframe), angelegt aus dem Rust Crate Kit.

## Aufbau

| Ordner | Inhalt |
| --- | --- |
| `app/` | die Anwendung: Identität, Ansichten, Panels, Kommandos, Texte |
| `kit/` | Kopien der Crates aus der zentralen Bibliothek |
| `xtask/` | Befehle rund um das Projekt |

Wie man die Anwendung ausbaut, Module zuschaltet und die Crates abgleicht, steht in [UEBERNAHME.md](UEBERNAHME.md).

## Bauen

Nötig sind Rust (stable) und unter Linux `clang` mit `mold` (sonst die Zeilen in `.cargo/config.toml` entfernen).

```sh
cargo run
cargo test --workspace
cargo clippy --workspace --all-targets
```

## Lizenz

Proprietär, siehe [LICENSE](LICENSE). Für enthaltene Open-Source-Bestandteile gelten deren Lizenzen, siehe [THIRD-PARTY.md](THIRD-PARTY.md).
