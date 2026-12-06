# Ein neues Projekt aus dem Rust Crate Kit anlegen

## 1. Kopie erzeugen

Im Ordner der Vorlage:

```sh
cargo xtask new ../note-app --id note-app --name "Note App"
```

- `--id`: technischer Name (Kleinbuchstaben, Ziffern, `-`). Er bestimmt den Programmnamen, `~/.config/<id>`, `~/.local/share/<id>` und die Fensterklasse.
- `--name`: der Name, den die Nutzer lesen.

Wer den Ordner selbst kopiert hat, führt darin `cargo xtask init --id … --name …` aus.

Geändert werden nur `app/Cargo.toml` (Programmname), `app/src/identity.rs`, `.vscode/launch.json`, `README.md` und `CLAUDE.md`. `README.md` und `CLAUDE.md` werden durch Fassungen für die Anwendung ersetzt; wer sie schon selbst geschrieben hat, behält seinen Text. Dazu entsteht `kit.lock`, bei `cargo xtask new` außerdem `.kit-library` (siehe Abschnitt 5).

## 2. Starten und Repository anlegen

```sh
cd ../note-app
cargo run
cargo test --workspace
git init && git add -A && git commit -m "Initial commit from Rust Crate Kit"
```

## 3. Die Anwendung bauen

Alles passiert in `app/`. `app/src/application.rs` zeigt je ein Beispiel; ersetze sie.

| Was | Wo |
| --- | --- |
| Kommando | `commands()`, Ausführung in `run()`, Titel `command.<id>` in beiden Katalogen |
| Neue Kommandogruppe | zusätzlich `category.<name>` in beiden Katalogen |
| Menü, Ribbon | `menus()`, `ribbon()` |
| Tastenkürzel | `keybindings()` (Format wie `kit/kit-keymap/keybindings.json`) |
| Ansicht der Seitenleiste | `views()`, `view_ui()`, Titel `view.<id>` |
| Panel | `panels()`, `panel_ui()`, Titel `panel.<id>` |
| Dokument-Tab | `Context::open_document`, `panel_title()`, `panel_ui()`, `request_close()` |
| Einstellung | `settings()`, lesen mit `Context::setting` |
| Statusleiste | `status_items()` |
| Dateien anzeigen | `open_file()`, Tab mit `Context::open_document(file_tab(path))`; solche Tabs zieht das Kit beim Umbenennen mit und schließt sie beim Löschen |
| Auf Umbenennen und Löschen reagieren | `file_changed()` |
| Ungespeicherte Änderungen | `unsaved()`, `save()`, `discard()`: Beim Schließen eines Tabs oder des Fensters fragt das Kit "Speichern, Verwerfen oder Abbrechen". Das Notizfeld in der Beispiel-App zeigt es. Der Tab einer gelöschten Datei bleibt offen, solange er ungespeichert ist. |
| Arbeitsordner | `Context::folder`, `Context::set_folder`; er wird für den nächsten Start gemerkt |
| Start, Fenstereinstellungen | `start()` (mit `CreationContext`, z. B. für Fensterhandles), `configure()` (Fenstersymbol, Renderer) |
| Arbeit in jedem Bild, eigene Dialoge | `tick()`, `overlay()`; Hintergrundarbeit mit `kit-tasks` |
| Eigener Zustand in der Sitzung | `save_state()`, `restore_state()` (Schlüssel `app`); Aufräumen in `exit()` |
| Eigener Tastenkontext | `key_context()` für `"when"`-Bedingungen in den Kürzeln |
| Eigene Symbole | `icons()`: Name und SVG |
| Datei-Befehle (Neu, Öffnen, Speichern, Rückgängig) | in `enabled()` freigeben und in `run()` ausführen; ohne das sind sie ausgegraut |

Dokument-Tabs stehen nach einem Neustart wieder in der Anordnung. Ihren Inhalt muss die Anwendung selbst wiederherstellen.

Die Tests in `app/src/tests.rs` prüfen, dass jeder Text in beiden Sprachen vorhanden und darstellbar ist.

## 4. Module

Module sind optionale Teile des Kits. Was die Anwendung nicht einschaltet, wird nicht mitkompiliert.

| Modul | Feature | Inhalt |
| --- | --- | --- |
| Explorer | `explorer` | Dateibaum eines Ordners in der primären Seitenleiste (erstes Symbol der Aktivitätsleiste); Menü "Datei" (Ordner öffnen/schließen), Strg+Umschalt+E (fokussieren), Einstellungen `explorer.*` |
| Terminal | `terminal` | Terminals als Tabs im unteren Bereich; Menü "Ansicht", Strg+` (fokussieren), Strg+Umschalt+` (neu), Einstellungen `terminal.*` |

Zum Ausprobieren:

```sh
cargo run --features explorer,terminal
```

Fest einschalten in `app/Cargo.toml`:

```toml
[features]
default = ["explorer", "terminal"]
```

Angemeldet werden die Module in `app/src/application.rs` in `modules()`; die Zeilen stehen schon da. Wer ein Modul nie braucht, kann Feature, Abhängigkeit und Zeile entfernen.

### Explorer

Der Explorer legt an, benennt um, dupliziert, verschiebt (mit der Maus ziehen) und löscht (nach Rückfrage, standardmäßig in den Papierkorb über `gio`). Änderungen von außen sieht er innerhalb einer Sekunde. Dateien anzeigen tut er nicht: Er ruft `open_file()` der Anwendung. `app/src/viewer.rs` ist dafür ein Beispiel, das Text nur zum Lesen zeigt; ersetze es durch deine Anzeige.

Tasten im fokussierten Baum: Pfeile, Enter (öffnen), Leertaste (Vorschau), Strg+N (neue Datei), Strg+Umschalt+N (neuer Ordner), F2 (umbenennen), Entf (löschen), Strg+D (duplizieren).

Ist ein Ordner geöffnet, starten neue Terminals darin.

### Terminal

Hat das Terminal den Fokus, gehören die Tasten der Shell: Strg+C bricht ab, Strg+V ist das Steuerzeichen. Kopiert und eingefügt wird mit Strg+Umschalt+C und Strg+Umschalt+V oder über das Kontextmenü. Von den Kürzeln der Anwendung wirken dann nur noch die des Terminals und "Unteren Bereich ein/aus".

Ein Code-Editor ist als Modul nicht vorgesehen: Er gehört eher zu einer IDE als in ein Grundgerüst. Für einfachen Text reicht `egui::TextEdit::multiline`; wer mehr braucht, schreibt ein eigenes Modul (`kit_app::Module`).

## 5. Die zentrale Crate-Bibliothek

Die Vorlage ist zugleich die **zentrale Crate-Bibliothek**: Hier werden die Crates entwickelt, jede Anwendung hat ihre eigene Kopie in `kit/` und ist damit für sich vollständig.

- Jede Crate hat ihre eigene Version in ihrer `Cargo.toml`.
- `kit.lock` (einchecken) hält fest, welche Version und welcher Inhalt kopiert wurde.
- `.kit-library` (nicht einchecken) merkt sich, wo die Bibliothek auf diesem Rechner liegt. `cargo xtask new` legt die Datei an. Sonst einmal `--library <ordner>` angeben oder die Umgebungsvariable `KIT_LIBRARY` setzen.

In der Anwendung:

```sh
cargo xtask kit status                         # Versionen vergleichen
cargo xtask kit update                         # alles Veraltete holen
cargo xtask kit update kit-fileview            # eine Crate samt dem, was sie braucht
cargo xtask kit add kit-neues                  # eine Crate holen, die noch fehlt
cargo xtask kit remove kit-altes               # eine überholte Crate entfernen (Umbenennung in der Bibliothek)
cargo test --workspace
```

| Anzeige bei `status` | Bedeutung |
| --- | --- |
| up to date | gleich wie in der Bibliothek |
| newer version in the library | kann geholt werden |
| not in this project | mit `kit add` holen, dann in `app/Cargo.toml` eintragen |
| only in this project | die Bibliothek hat sie nicht (mehr), etwa nach einer Umbenennung; mit `kit remove` entfernen |
| changed in this project | in der Anwendung geändert; wird nicht überschrieben |
| this project has a newer version | wird nicht überschrieben |
| differs although the version is the same | in der Bibliothek wurde vergessen, die Version zu erhöhen |
| only in this project | gibt es in der Bibliothek nicht |

Vor `update` committen. Eigene Änderungen werden nur mit `--force` überschrieben. Wenn sich eine Schnittstelle geändert hat, meldet das der Compiler.

`xtask/` selbst wird nicht abgeglichen; bei Bedarf den Ordner von Hand kopieren.

## 6. Eine Crate in die Bibliothek übernehmen

Eine Crate aus einer Anwendung gehört in die Bibliothek, wenn sie

- keine Fachlogik und keinen Namen der Anwendung enthält,
- nur von Crates in `kit/` und fremden Bibliotheken abhängt,
- ihre Texte in Katalogen für Deutsch und Englisch hat,
- eigene Tests hat.

Ordner nach `<bibliothek>/kit/kit-<name>` kopieren, in `Cargo.toml` Name `kit-<name>` und eine eigene `version` setzen, Abhängigkeiten innerhalb des Kits als `path = "../kit-…"` schreiben, `cargo test --workspace` in der Bibliothek ausführen. In der Anwendung danach `cargo xtask kit update kit-<name> --force`, damit sie als kopiert vermerkt ist.
