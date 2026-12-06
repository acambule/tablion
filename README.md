# Tablion

Dateimanager für Linux mit Tab-Gruppen, Mehrfach-Ansicht (1/2/4 Panes) und Brotkrumen-Pfadleiste. Wird in Rust neu geschrieben (egui/eframe, [Rust Crate Kit](../rust-crate-kit)); die bisherige Python-Version liegt in [tablion-legacy/](tablion-legacy/).

Status: Phase 1 des [Feature-Plans](docs/feature-plan.md). Die Anwendung startet mit einem leeren Fenster; Dateiansicht und Dateioperationen folgen in den nächsten Phasen.

## Aufbau

| Ordner | Inhalt |
| --- | --- |
| `src/` | Cargo-Workspace (Anwendung, Crates, Kopie des Kits) |
| `docs/` | [Feature-Plan](docs/feature-plan.md), [Architektur](docs/architektur.md) |
| `spikes/` | Wegwerf-Prototypen (Phase 0: Drag & Drop und Zwischenablage unter Wayland) |
| `tablion-legacy/` | Python-Version als Referenz |

## Bauen

Nötig sind Rust (stable) und unter Linux `clang` mit `mold`.

```sh
cd src
cargo run
cargo test --workspace
```

## Lizenz

[EUPL-1.2](LICENSE). Für enthaltene Bestandteile Dritter gelten deren Lizenzen, siehe [src/THIRD-PARTY.md](src/THIRD-PARTY.md).
