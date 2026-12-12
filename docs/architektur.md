# Tablion (Rust) – Architektur

Stand: 05.12.2026. Entwurf, noch nicht umgesetzt. Feature-Umfang und Reihenfolge: [feature-plan.md](feature-plan.md).

## 1. Warum die Python-Version abgestürzt ist

Ausgewertet wurden Code, `coredumpctl`, Journal und `debug.log` auf dem Entwicklungsrechner.

| Befund | Beleg | Sicherheit |
| --- | --- | --- |
| 9 Segfaults (10.08.–04.09.2026), alle in `QSortFilterProxyModelPrivate::proxy_to_source` | coredumps | belegt |
| Ursache: gespeicherter `QModelIndex` (Drop-Ziel), der nach einer Modelländerung weiterbenutzt wird (`pane_controller.py:3758`, `:2669`) | Code und Zeitverlauf | sehr wahrscheinlich, nicht nachgestellt |
| `NameError: FileOperationTask` machte lokales Kopieren/Verschieben/Drop monatelang unbrauchbar, ohne Meldung (242 Logzeilen). In allen 9 abgestürzten Prozessen trat er vorher auf | `debug.log` | belegt |
| 2 Abbrüche waren eingefrorene Fenster: synchroner Netzzugriff im Drop-Handler, danach zwangsweise beendet | coredumps, Journal | belegt |
| Remote-Zugriffe, OneDrive-Anmeldung (bis ca. 15 min Warten), Archive und viele Dateizugriffe laufen im UI-Thread | Code | belegt |
| Symlinks werden vor jeder Operation aufgelöst: Löschen oder Verschieben eines Links trifft das Ziel (`models/file_operations.py:35`) | Code | belegt |
| OneDrive-Listing liest nur die erste Seite; ein "Verschieben" löscht danach die ganze Quelle (`onedrive_client.py`, `list_children`) | Code | belegt |
| Konfiguration wird nicht atomar geschrieben; eine defekte `navigator.json` wird durch Standardwerte ersetzt | Code | belegt |

Der Bereich Remote (OneDrive, Office-Web) gehört vorerst nicht zum Umfang; die Befunde dazu bleiben hier als Lehre stehen.

Der Wechsel zu Rust beseitigt nur einen Teil davon (Use-after-free, den `NameError`). Blockierende Zugriffe, Datenverlust und verschluckte Fehler muss die Architektur verhindern.

## 2. Verbindliche Regeln

| Nr. | Regel | Durchsetzung |
| --- | --- | --- |
| R1 | **Der UI-Thread macht kein I/O.** Kein `std::fs`, Netz oder Unterprozess in UI-Crates | Crate-Grenzen; `clippy.toml` mit `disallowed-methods` in UI-Crates; Test mit künstlich hängendem Backend |
| R2 | **Keine Zeilennummern oder Indizes über Frames, Dialoge oder Antworten hinweg.** Einträge haben eine stabile ID | Typen: `EntryId` statt `usize` an allen Schnittstellen |
| R3 | **Verzeichnisinhalte sind unveränderliche, nummerierte Momentaufnahmen.** Veraltete Antworten werden verworfen | `Generation` in jeder Anfrage und Antwort |
| R4 | **Flüchtiger UI-Zustand ist ein Enum.** Drag, Umbenennen, Menü, Dialog schließen sich gegenseitig aus. Aufräumen löscht nie Nutzerdaten | `enum Interaction`; Property-Tests |
| R5 | **Aktionen arbeiten auf einer eigenen Kopie ihrer Ziele** und prüfen diese vor der Ausführung erneut. Leere Auswahl heißt: nichts tun | `OperationRequest` besitzt Pfade und erwartete Identität (Gerät/Inode) |
| R6 | **Genau ein Weg verändert Dateien:** die Operations-Engine. Auch Archive, Wiederherstellen, Batch-Umbenennen | Schreibende Dateifunktionen sind nur in `kit-fileops` erlaubt (clippy) |
| R7 | **Operanden werden nie kanonisiert.** Symlinks sind eigene Objekte; Namen bleiben `OsString`/Bytes | `symlink_metadata`, dir-fd-basierte Traversierung ohne Follow; Tests mit Links und Nicht-UTF-8-Namen |
| R8 | **Nichts wird überschrieben, bevor der Ersatz vollständig ist** | temporäre Datei, fsync, `renameat2` (`RENAME_NOREPLACE` bzw. Austausch) |
| R9 | **Fehler sind nie "nicht vorhanden".** Unvollständige Listings sind markiert und erlauben weder Löschen noch Überschreiben | `Listing { complete: bool }` |
| R10 | **Jede Anfrage ist abbrechbar und hat eine Frist.** Beenden wartet nie unbegrenzt | `CancelToken`, Deadlines |
| R11 | **Kein `unwrap`/`expect`/`panic!` im Produktivcode**, kein ungeprüfter Indexzugriff in Engine und Dateisystemschicht | clippy `unwrap_used`, `expect_used`, `panic`, `indexing_slicing` auf `deny` |
| R12 | **Jeder Fehler erreicht den Nutzer** und das Log | gemeinsamer Fehlertyp, Meldungszentrale, `#[must_use]` |
| R13 | **Persistenz ist atomar, versioniert und zerstört nichts** | siehe Abschnitt 8 |

## 3. Schichten und Crates

Der Cargo-Workspace liegt in `src/`; die Pfade unten sind relativ dazu.

Es gilt die Kit-Regel: Jede Schicht kennt nur die darunter, Verhalten liegt in Crates ohne UI, `kit/` enthält keine Fachlogik. Alle Namen unten sind Vorschläge.

```
app/                    Tablion: Zusammenbau, Kommandos, Dialoge, Texte
crates/                 fachliche Crates von Tablion
  tablion-core          Zustand und Verhalten ohne UI: Gruppen, Panes, Tabs, Verlauf, Navigator
  tablion-views         Tablion-spezifische egui-Ansichten
  tablion-import        Übernahme der Daten aus der Python-Version
kit/ (generisch, Entwicklung in der Bibliothek rust-crate-kit)
  UI       kit-fileview, kit-pathbar, kit-workspaces-view, kit-dialogs
  Plattform kit-dnd, kit-clipboard, kit-instance, kit-volumes
  Logik    kit-tasks, kit-fs, kit-fileops, kit-workspaces, kit-xdg, kit-thumbnails
```

`crates/` liegt neben `kit/`, weil `kit/` mit der Bibliothek abgeglichen wird. Sobald die erste Crate dort entsteht, muss `members` in `Cargo.toml` um `crates/*` ergänzt werden.

## 4. Datenmodell

```rust
enum Location {
    Local(PathBuf),
    Virtual(VirtualKind),          // Papierkorb, Laufwerke, Suchergebnis
}

struct EntryId { location: LocationId, name: OsString }

struct Snapshot {
    generation: Generation,
    entries: Arc<[Entry]>,         // unveränderlich
    complete: bool,
    error: Option<FsError>,
}

struct Workspace { id: WorkspaceId, name: String, icon: IconRef, split: Split, panes: [Option<Pane>; 4], active: PaneSlot }
struct Pane      { tabs: Vec<Tab>, active: TabId }
struct Tab       { id: TabId, location: Location, history: History, pinned: bool, view: ViewState }
struct ViewState { mode: ViewMode, zoom: u16, sort: Sort, selection: HashSet<EntryId>, anchor: Option<EntryId> }
```

- `Location` ist ein Enum, damit sich Remote später ergänzen lässt, ohne die Schnittstellen umzubauen.
- "Tab-Gruppe" heißt im Code `Workspace`. `TabGroup` ist im Kit schon belegt (eine Tab-Leiste).
- Auswahl und Fokus hängen an `EntryId` und überleben Sortieren, Filtern und Neuladen.

## 5. Nebenläufigkeit

```
UI-Thread (egui)                          Hintergrund
  liest Zustand und Snapshots   Command →  kit-fs: Listing, Metadaten, Watcher
  zeichnet                                  kit-fileops: Operations-Warteschlange
  erzeugt Kommandos             ← Event     kit-thumbnails, kit-xdg
                                  + request_repaint()
```

- `kit-tasks` stellt Worker-Pools, Kanäle, Abbruch, Fortschritt und das Wecken der Oberfläche bereit. Das Kit hat dafür heute nichts.
- **Ein begrenzter Pool pro Einhängepunkt.** Ein hängender NFS-, SMB- oder FUSE-Aufruf lässt sich nicht abbrechen. Der Pool darf dann nur seinen eigenen Mount blockieren; nach Ablauf der Frist zeigt der Tab "Laufwerk antwortet nicht" und bleibt bedienbar.
- Jeder Job läuft in `catch_unwind`. Eine Panik wird zum fehlgeschlagenen Job mit Meldung, nicht zum Programmende.
- Kanäle sind begrenzt, große Listings kommen in Paketen. Pro Frame wird nur ein Zeitbudget an Events verarbeitet.
- Caches (Snapshots, Icons, Thumbnails, Texturen) haben feste Obergrenzen.

## 6. Dateisystemschicht (`kit-fs`)

- Trait `Backend` mit `list`, `stat`, `watch`, `capabilities`. Lokal und Papierkorb setzen ihn um.
- Listing streamt: erst Namen und Typen, Metadaten für sichtbare Zeilen zuerst.
- Sortieren und Filtern im Hintergrund auf echten Werten (die Python-Version verglich Anzeigetexte), Ordner zuerst, natürliche Reihenfolge.
- Beobachtung über inotify; bei Überlauf, Watch-Limit oder Netzlaufwerk Rückfall auf seltenes Neuladen und manuelles F5.
- Zielgröße: 100 000 Einträge ohne spürbares Stocken.

`kit-explorer` wird dafür nicht ausgebaut: synchron, ohne Metadaten und Mehrfachauswahl, liest jede Sekunde neu. Übernommen werden einzelne Helfer (natürliche Sortierung, Namensfunktionen).

## 7. Operations-Engine (`kit-fileops`)

Ablauf jeder Operation: **planen → Konflikte klären → ausführen → prüfen → abschließen.**

- Arten: kopieren, verschieben, löschen, Papierkorb, wiederherstellen, umbenennen (auch Batch), anlegen, verlinken, packen, entpacken.
- Fortschritt in Bytes und Dateien; Pause, Abbruch; mehrere Aufträge in einer Warteschlange.
- Konfliktdialog: überschreiben, beide behalten, überspringen, Ordner zusammenführen, "für alle". Die Engine fragt per Event, die UI antwortet per Kommando; der UI-Thread blockiert nie.
- Fehler je Eintrag: wiederholen, überspringen, abbrechen. Am Ende ein Bericht.
- Ziel im eigenen Unterbaum wird über Gerät/Inode abgelehnt.
- Kopien entstehen unter temporärem Namen. Halbe Dateien werden entfernt.
- Verschieben über Gerätegrenzen löscht die Quelle erst nach erfolgreicher, geprüfter Kopie.
- Metadaten (Zeiten, Rechte, xattrs), Symlinks, Sonderdateien (FIFO, Gerät) und Sparse-Dateien werden ausdrücklich behandelt.
- Journal auf Platte: Nach einem Absturz meldet Tablion unterbrochene Aufträge und räumt temporäre Namen auf. Auf dem Journal setzt später Rückgängig auf.
- Papierkorb nach freedesktop-Spezifikation, auch `.Trash-<uid>` auf anderen Laufwerken.
- Das Protokoll (Kommandos, Events) ist serialisierbar. So kann die Engine später in einen eigenen Prozess wandern, damit laufende Kopien einen Absturz der Oberfläche überleben. Zu Beginn läuft sie in Threads.

**Laufwerke ohne volle POSIX-Fähigkeiten:** Das Projektlaufwerk des Entwicklungsrechners ist ein FUSE-Laufwerk (`fuseblk`). Dort ist nicht gesichert, dass `renameat2` mit Flags, Rechte, Symlinks oder xattrs funktionieren. Die Engine fragt die Fähigkeiten je Einhängepunkt ab, hat für R8 einen Ersatzweg und meldet, was nicht übernommen werden konnte. Die Pflichttests laufen auch auf einem solchen Laufwerk.

## 8. Persistenz

| Datei | Inhalt |
| --- | --- |
| `~/.config/tablion/` | Einstellungen, Tastenbelegung |
| `~/.local/state/tablion/workspaces.json` | Gruppen, Panes, Tabs |
| `~/.local/state/tablion/session.json` | Fenster und Oberfläche |
| `~/.local/share/tablion/places.json` | Seitenleiste |
| `~/.local/state/tablion/` | Journal, Logs, Absturzberichte |

- Schreiben: temporäre Datei, fsync, rename, fsync des Ordners.
- Jede Datei hat eine Schemaversion. Unlesbare oder neuere Dateien werden gesichert und **nicht** mit Standardwerten überschrieben. Das Verhalten des Kits (`kit-session` lädt dann Standardwerte und speichert später darüber) muss dafür geändert werden.
- Die Sitzung wird laufend gesichert (entprellt), nicht erst beim Beenden. Ein Rückstand an Generationen (z. B. 3) bleibt erhalten.

## 9. Fehler, Abstürze, Diagnose

- `panic = "unwind"` bleibt. Ein Panic-Hook schreibt Bericht mit Backtrace.
- Eine Panik im UI-Thread beendet das Programm. Dagegen helfen laufende Sicherung, Journal und Wiederherstellung beim Neustart, nicht der Versuch weiterzuzeichnen. Startet Tablion zweimal kurz hintereinander mit Absturz, bietet es einen sicheren Start an (ohne letzte Tabs).
- Logging mit `tracing`: Stufen, Rotation, asynchron, nichts pro Mausbewegung, Pfade abschaltbar.
- Fehlerhafte Bilddateien dürfen nur den Thumbnail-Job treffen; externe Thumbnailer laufen als Prozess mit Zeit- und Speicherlimit.

## 10. Tests

- Jede Operationsart hat Tests auf temporären Verzeichnissen. Tests schreiben nie in Nutzerordner.
- Pflichtfälle: Symlinks (auch defekte und auf Ordner), Nicht-UTF-8-Namen, Zeilenumbrüche und Leerzeichen in Namen, Ziel im eigenen Unterbaum, fehlende Rechte, volle Platte, Abbruch mitten in der Operation, Ziel erscheint während der Operation.
- Fehlerinjektion über ein Test-Backend: langsam, hängend, unvollständig, widersprüchlich.
- Zustandslogik (`tablion-core`) mit Property-Tests: zufällige Ereignisfolgen, nie ungültige IDs.
- UI-Tests über `egui` ohne Fenster, wie im Kit vorhanden.
- CI: `cargo test --workspace`, `cargo clippy` mit den Regeln aus Abschnitt 2, `cargo deny`.
