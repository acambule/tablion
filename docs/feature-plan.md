# Tablion (Rust) – Feature-Plan zur Funktionsparität

Stand: 05.12.2026. Grundlage: Tablion 0.9.12 (`tablion-legacy/`, ca. 20 000 Zeilen Python) und `rust-crate-kit` (egui/eframe 0.36, winit 0.30). Technische Regeln: [architektur.md](architektur.md).

Aufwand: **S** = Tage, **M** = 1–3 Wochen, **L** = mehr. Grobe Schätzung, nach Phase 0 neu bewerten.

## 1. Zusammenspiel mit anderen Programmen

Tablion wird für **Wayland** entwickelt (KDE). X11 ist kein Ziel.

egui/winit bringen unter Wayland weder Drag-and-Drop mit anderen Programmen noch eine Datei-Zwischenablage mit, und Strg+C/X/V kommen nicht als Tastendruck bei der Tastenbelegung an. Der Prototyp aus Phase 0 (`spikes/phase0/`) zeigt, dass eine eigene Wayland-Anbindung neben eframe diese Lücke schließt.

## 2. Entscheidungen

### Getroffen (05.12.2026)

| Thema | Entscheidung |
| --- | --- |
| Lizenz | Tablion bleibt unter EUPL-1.2. Das Kit gehört uns und darf so mitveröffentlicht werden (Prüfung unten) |
| Remote | Der gesamte Bereich (OneDrive, Remote-Clouds, Office-Web) bleibt vorerst außen vor |
| Gruppen-Tabs | Tabs zwischen Gruppen verschieben kommt in Phase 3, Gruppen einklappen später |
| Plattform | Wayland; X11 wird nicht unterstützt (06.12.2026) |
| Phase 0 | bestanden, weiter mit eigener Wayland-Anbindung (06.12.2026) |
| Kit-Änderungen | In `rust-crate-kit` erlaubt, **jeweils nach Absprache**, mit Versionserhöhung (`UEBERNAHME.md`) |

### Offen

| Nr. | Frage | Vorschlag |
| --- | --- | --- |
| E4 | Flatpak weiterhin unterstützen? | RPM zuerst, Flatpak danach |

### Lizenzprüfung

Geprüft mit `cargo metadata` über alle Abhängigkeiten der Kit-Anwendung mit den Modulen Explorer und Terminal. Keine Abhängigkeit spricht gegen EUPL-1.2:

| Bestandteil | Lizenz | Folge |
| --- | --- | --- |
| Rust-Bibliotheken | MIT, Apache-2.0, BSD, Zlib, ISC, BSL-1.0, Unicode-3.0 (bzw. zur Wahl) | freizügig; Lizenztexte und Vermerke mitliefern |
| `self_cell` | Apache-2.0 oder GPL-2.0-only | Apache-2.0 wählen |
| `r-efi` | MIT, Apache-2.0 oder LGPL | MIT/Apache-2.0 wählen |
| Standardschriften von egui | OFL-1.1, Ubuntu Font Licence 1.0 | behalten ihre eigene Lizenz, Texte mitliefern |
| Symbole (Codicons) | CC BY 4.0 | behalten ihre Lizenz, Namensnennung (im "Über"-Dialog vorhanden) |

Zu tun: Im Tablion-Repository `LICENSE` und das Feld `license` im Workspace auf EUPL-1.2 setzen; in der `LICENSE` des Kits steht noch der Platzhalter "[Rechteinhaber eintragen]". Neue Abhängigkeiten prüft `cargo deny` in der CI. Dies ist eine technische Prüfung, keine Rechtsberatung.

## 3. Kit: vorhanden und fehlend

**Direkt nutzbar:** Fensterrahmen und Titelleiste, Menü/Ribbon, Aktivitäts-, Seiten- und Statusleiste, Docking-Modell (`kit-layout`, beliebige Teilungen mit eigenen Tabs), Kommandos, Tastenbelegung, Einstellungen, Farbschemata, Übersetzungen (de/en), Sitzungsspeicher, Terminal-Modul, Dateivorlagen.

### Zu ändern

| Crate | Was fehlt | Aufwand |
| --- | --- | --- |
| kit-app | Haken für die Anwendung: Start, Tick, Zustand speichern/laden, eigener Tastenkontext | S |
| kit-app | Zugriff auf Layout und aktives Panel; Dock-Ereignisse an die Anwendung (werden heute verworfen); Layout austauschen | M |
| kit-app | Bereich für Gruppenleiste/Werkzeugleiste; `NativeOptions`, Fenstersymbol, Startargumente | S |
| kit-app | Panic-Hook, Logdatei, absturzsicheres Speichern | S |
| kit-session | defekte oder neuere Sitzungsdatei sichern statt überschreiben | S |
| kit-shell | Strg+C/X/V an die Tastenbelegung durchreichen, ohne Textfelder zu stören | S–M |
| kit-shell (Dock) | Tab-Kontextmenü, Icon, Anheften, "+", Überlauf, Doppel-/Mittelklick, Ablageziele außerhalb, eindeutige IDs | M |
| kit-layout | feste Teilungen 1/2/4, leere Plätze behalten, freies Teilen abschaltbar | M |
| kit-icons | eigene SVG-Icons registrieren, farbige Icons | S |
| kit-settings | eigene Einstellungsseiten, Listen | M |
| neu in kit-app | Schriften-Rückfall auf Systemschriften (sonst Kästchen bei CJK u. a. in Dateinamen) | M |

### Neu zu bauen

| Crate | Aufgabe | Aufwand | Risiko |
| --- | --- | --- | --- |
| kit-tasks | Hintergrundaufträge, Abbruch, Fortschritt, UI wecken | M | niedrig |
| kit-fs | asynchrones Listing mit Metadaten, Beobachtung, Sortierung | L | mittel |
| kit-fileops | Operations-Engine, Konflikte, Papierkorb, Journal | L | **hoch** (Datensicherheit) |
| kit-fileview | virtualisierte Detailansicht (Baum, Spalten) und Icon-Ansicht, Auswahl, Gummiband, Umbenennen im Feld | L | mittel–hoch |
| kit-workspaces (+ view) | **Gruppen-Tabs:** umschaltbare Layouts mit Name und Icon, Leiste, Verschieben zwischen Gruppen | M | mittel |
| kit-pathbar | Brotkrumen mit Ordnermenüs, Überlauf, Eingabe mit Vervollständigung | M | mittel |
| kit-dnd | Ziehen von und zu anderen Programmen (Wayland) | M–L | mittel (im Prototyp belegt) |
| kit-clipboard | Datei-Zwischenablage mit mehreren MIME-Typen | S–M | niedrig–mittel (im Prototyp belegt) |
| kit-xdg | MIME-Typen, `.desktop`, "Öffnen mit", Standardprogramme, System-Icons | L | mittel |
| kit-volumes | Laufwerke, Einhängen, Auswerfen (UDisks2) | M | mittel |
| kit-instance | Einzelinstanz mit Weitergabe der Argumente | S–M | mittel (Fokus unter Wayland) |
| kit-dialogs | Icon-Auswahl, Dateiauswahl | M | niedrig |
| kit-thumbnails | Vorschaubilder (neu gegenüber der Python-Version, nach 1.0) | M–L | mittel |

## 4. Phasen

Jede Phase endet mit einer benutzbaren, getesteten Anwendung bzw. einem klaren Ergebnis.

### Phase 0 – Machbarkeit: bestanden (06.12.2026)

| Geprüft unter KDE/Wayland | Ergebnis |
| --- | --- |
| Dateien hineinziehen, mit Position, als Kopieren und Verschieben | funktioniert |
| Dateien hinausziehen, auch als Verschieben | funktioniert |
| Kopieren per Tastenkürzel in ein anderes Programm | funktioniert |
| Zweite Instanz aus der Konsole | Fenster blinkt in der Leiste (ohne Aktivierungs-Token erwartbar) |
| Ziehen aus Ark | wird abgelehnt: Ark liefert keine Dateiliste, sondern `application/x-kde-ark-dndextract-*` (D-Bus), Umsetzung in Phase 5 |

Noch nicht belegt und in Phase 4 bzw. 5 nachzuholen: Ausschneiden in beide Richtungen, Einfügen aus anderen Programmen, Browser, Symlinks, 100 000 Zeilen und Schriften (Phase 2).

### Phase 1 – Gerüst und Kit-Grundlagen: erledigt (06.12.2026)

Der Workspace liegt in `src/`. Alle Pfade in diesen Dokumenten, die mit `app/`, `crates/` oder `kit/` beginnen, sind relativ dazu.

| Bereich | Umsetzung |
| --- | --- |
| Projekt | aus dem Kit erzeugt (`--id tablion`), Lizenz EUPL-1.2, `tablion-legacy/` bleibt als Referenz |
| kit-app 0.3.1 | Haken der Anwendung: `start`, `configure`, `tick`, `overlay`, `key_context`, `save_state`/`restore_state`, `exit`, `icons`; Absturzberichte und Logdatei (`~/.local/state/tablion/`) |
| kit-session 0.2.0 | defekte oder neuere Sitzungsdatei wird gesichert (letzte 5), Ordner wird beim Schreiben mitgesichert |
| kit-shell 0.2.0 | Strg+C/X/V erreichen die Tastenbelegung, Textfelder behalten ihr Verhalten |
| kit-icons 0.2.0 | Anwendungen registrieren eigene SVG-Symbole |
| kit-settings 0.2.0 | `state_dir()` |
| kit-tasks 0.1.0 (neu) | Hintergrundaufträge mit Spuren (Lanes), Abbruch, Fristen, Fortschritt, Fehlerfang |
| Regeln erzwungen | R1 (kein I/O im UI-Crate) und R11 (kein `unwrap`/`expect`/`panic!`/Indizieren) per Clippy; geprüft mit absichtlich verbotenem Code |
| Prüfung | `cargo deny` (Lizenzen, Quellen), CI in `.github/workflows/ci.yml`, Editor-Konfiguration in `.vscode/` |
| Nachweis | ein fehlschlagender oder abstürzender Hintergrundjob erzeugt nur eine Meldung (Tests in `app/src/tests.rs`) |

**Nicht geprüft:** der Lauf der CI auf GitHub, die LLDB-Startkonfiguration in VS Code, und ein echter Absturz mit Bericht (getestet ist das Schreiben und Aufräumen der Berichte).

**Auf spätere Phasen verschoben:** Schriften-Rückfall (Phase 2), Layout-Zugriff, Dock-Ereignisse und Bereich für die Gruppenleiste (Phase 3), Texte aus den `.ts`-Dateien (jeweils mit dem Feature), Startargumente (wirken in `main` und `start`, kein Kit-Code nötig).

### Phase 2 – Dateien ansehen (L)

- `kit-fs` (lokal), `kit-fileview`: Details mit aufklappbarem Baum, Liste, Icons.
- Spalten Name, Größe, Typ, Geändert; ein-/ausblendbar; Sortierung, Ordner zuerst.
- Mehrfachauswahl, Gummiband, Tippsuche, Tastaturbedienung.
- Versteckte Dateien (Strg+H), Zoom (Strg+Mausrad, 50–300 %), F5.
- Navigation: Zurück, Auf; `kit-pathbar` vollständig.
- Datei öffnen mit Standardprogramm.
- Beobachtung per inotify in `kit-fs` (Architektur, Abschnitt Beobachtung). Vor der Aufnahme der Abhängigkeit (`inotify`, sonst `notify`) `cargo deny check licenses bans sources` ausführen. Der Sekundentakt der Seitenleiste entfällt dann für beobachtbare Ordner.

**Stand (06.12.2026), Phase 2 abgeschlossen:** `kit-fs` 0.6 (mit `Lists` für kurz gelesene Ordner und Beobachtung per inotify), `kit-pathbar` 0.2, `kit-fileops` 0.2 (nur die Operationen der IDE-Seitenleiste und `open`, wird in Phase 4 zur Engine), `kit-fileview` 0.7, `kit-icons` 0.3 und `kit-app` 0.4 stehen. Tablion zeigt einen Ordner als Tabelle in einem Tab (Startordner aus dem Aufruf, sonst letzter Stand, sonst Home): Spalten, Sortierung, Auswahl, Gummiband, Tippsuche, Tastatur, Ordner aufklappen, Zurück/Vorwärts/Auf (Alt+Pfeile, Rücktaste), Strg+H, F5, Zoom 50–300 % (Strg+Mausrad, Strg+Plus/Minus/0, wird gespeichert), Ansichten Details, Symbole und Kompakt (Strg+1/2/3, wird gespeichert, Auswahl und Zoom bleiben beim Wechsel), Werkzeugleiste (Zurück, Vor, Auf, Aktualisieren, Pfadleiste über die ganze Breite, Versteckte Dateien, Ansichtsmenü mit Ansicht, Sortierung, Spalten und Standardansicht), Pfadleiste (Brotkrumen mit Ordnermenüs und Tooltips, Überlauf „…“, Stift-Knopf oder Strg+L zum Eintippen, Vorschläge als Popup mit Pfeiltasten und Tab), Statusleiste (Anzahl, Auswahl mit Größe, Lesezustand, Zoom mit −/+/Zurücksetzen), Beobachtung der gezeigten Ordner per inotify (ein Thread, Änderungen werden 200 ms gebündelt; Ordner ohne Beobachtung werden alle 5 s neu gelesen, der Sekundentakt der IDE-Seitenleiste entfällt für beobachtete Ordner), Hover und Tooltip an Einträgen, Banner mit „Erneut versuchen“ bei unlesbaren oder unvollständigen Ordnern, Öffnen mit dem Standardprogramm (`xdg-open` in einem Hintergrundauftrag). Schriften-Rückfall über fontconfig (japanischer Dateiname im echten Fenster geprüft). Aufgefallen beim Test: der Papierkorb öffnet als gewöhnlicher Ordner, siehe Phase 4 (virtueller Ort). Strg+F gehört zur Namenssuche in Phase 5, das Kontextmenü für Einträge in Phase 4. **Nicht geprüft und bei Gelegenheit nachzuholen:** ein echtes hängendes Laufwerk (nur mit 0 ms Frist simuliert), Netzlaufwerke (inotify meldet dort nur lokale Änderungen), die Bedienung der Maus im echten Fenster (nur kopflos getestet), das Aussehen des geöffneten Ansichtsmenüs und des Vorschlags-Popups der Pfadleiste.

**Fertig, wenn** ein Ordner mit 100 000 Einträgen flüssig bleibt und ein hängendes Test-Laufwerk die Oberfläche nicht blockiert.

### Phase 3 – Gruppen, Tabs, Split (L) – Kern von Tablion

- Datei-Tabs: verschieben, neu, schließen, anheften (Navigation im angehefteten Tab öffnet neuen), Mittelklick, Kontextmenü, Ziehen als Ordner.
- Tab-Gruppen: Standardgruppe (unsichtbar, solange allein), Strg+G "Gruppieren", neue Gruppe (Standard-Tab oder Tabs kopieren), umbenennen mit Icon, schließen mit Rückfrage, Reihenfolge.
- Split 1/2/4 je Gruppe, Umschalter mit letztem Modus, aktives Pane hervorgehoben, inaktive abgedunkelt.
- Laufende Sitzungssicherung und Wiederherstellung inklusive Verlauf, Rollposition, Auswahl.
- Neu: Tabs zwischen Gruppen verschieben.

**Fertig, wenn** eine Sitzung nach `kill -9` vollständig zurückkommt.

**Stand (06.12.2026), Phase 3 weitgehend umgesetzt:** Neu im Kit: `kit-workspaces` 0.1 (Modell ohne UI: Gruppen, bis zu vier Panes, Tabs mit Nutzlast, angeheftete Tabs vorn, stabile IDs, JSON mit Schemaversion), `kit-workspaces-view` 0.1.1 (Gruppenleiste, Tab-Leisten mit Überlauf, Kontextmenü, Ziehen von Tabs und Gruppen, Raster 1/2/4, aktives Pane hervorgehoben), `kit-session` 0.3 (`write_text` mit Generationen, `keep_unusable`), `kit-shell` 0.3 und `kit-app` 0.5 (die Anwendung zeichnet die Mitte selbst: `owns_center`/`center_ui`), `kit-fileview` 0.8 (Widget-IDs relativ zum Ui, damit mehrere Tabellen nebeneinander arbeiten; `History::parts`/`from_parts`; Auswahl und Rollposition wiederherstellen). In Tablion: `tablion-core` (Zustand eines Tabs, `workspaces.json` atomar mit drei Generationen, beschädigte Datei bleibt erhalten, neuere Fassung wird nie überschrieben, Speichertakt) und `app/src/desk.rs` (Tabs neu/schließen/wiederherstellen/anheften, Strg+Tab, Gruppen neu/kopieren/umbenennen mit Symbol/schließen mit Rückfrage, Strg+G, Split 1/2/4 mit Umschalter auf den letzten Modus, F6). Nur das aktive Tab jedes sichtbaren Panes hat Leser und Beobachtung. Angeheftete Tabs öffnen bei Navigation einen neuen Tab. Test: Sitzung kommt ohne `exit()` zurück. **Offen:** Ziehen als Ordner (Phase 5), Symbolauswahl für Gruppen (nur sieben feste Symbole bis `kit-dialogs`), Einstellung „Gruppe mit Kopien“ (Phase 7), Prüfung von Ziehen und Kontextmenüs mit der Maus im echten Fenster.

### Phase 4 – Dateioperationen (L)

- `kit-fileops` mit Fortschritt, Abbruch, Warteschlange, Konfliktdialog, Journal.
- Neuer Ordner, neue Datei (mit Umbenennen im Feld; Abbrechen löscht nicht ungefragt), Umbenennen (F2, langsamer Doppelklick), Duplizieren (Strg+D).
- Löschen in den Papierkorb (Entf), endgültig (Umschalt+Entf, Papierkorb, `/tmp`), immer mit Rückfrage; Hinweis in der Statusleiste für temporäre Ordner.
- Papierkorb als eigener Ort, nicht als Ordner: `Location::Virtual(Trash)` mit einem Papierkorb-Backend in `kit-fs` (liest `~/.local/share/Trash/{files,info}` und `.Trash-<uid>` der Laufwerke nach freedesktop-Spezifikation). Darstellung: Name „Papierkorb“ und Symbol in Pfadleiste und Tab, Spalten „Ursprünglicher Ort“ und „Gelöscht am“ statt Änderungsdatum, Originalnamen aus den `.trashinfo`-Dateien. Funktionen: Wiederherstellen (auch nach Umbenennen bei Namenskonflikt), endgültig löschen, Papierkorb leeren mit Rückfrage; „Öffnen“ im Papierkorb zeigt die Datei, ohne sie herauszunehmen. Wird auch erkannt, wenn der Pfad (`trash:///`, `~/.local/share/Trash/files`) eingetippt oder per Lesezeichen gewählt wird.
- `kit-clipboard`: Kopieren, Ausschneiden (abgeblendet), Einfügen.
- Verknüpfung anlegen.

**Stand (06.12.2026), Schritt 1 (Engine-Kern):** `kit-fileops` 0.3 enthält `engine`: serialisierbares Protokoll (`OperationRequest`, `Command`, `Event`, `Report`; Pfade als Bytes), Anlegen (Datei, Ordner, Symlink), Umbenennen, Kopieren, Verschieben, Löschen und Verlinken, Abbruch, Pause, Warteschlange (`Engine`, ein Arbeitsthread) und Fragen per Event (Konflikt, Fehler). Dateien entstehen unter `.tablion-tmp-…` und kommen per `renameat2(RENAME_NOREPLACE)` an ihren Platz (Ersatzweg je Laufwerk: Hardlink, dann Prüfen und Umbenennen mit Warnung `WeakReplace`). Verschieben über Laufwerke löscht die Quelle erst nach geprüfter Kopie (Inhalt wird zurückgelesen). Sparse-Dateien bleiben dünn, auch wo `SEEK_DATA` fehlt (ntfs-3g). Was ein Laufwerk nicht übernimmt (Besitzer, Rechte, Zeiten, xattrs), steht als Warnung im Bericht. Alle Pflichtfälle aus Abschnitt 10 haben Tests (41), grün auf tmpfs und auf dem FUSE-Laufwerk des Projekts (`KIT_FILEOPS_TEST_DIR`). **Nicht echt geprüft:** volle Platte (nur per Fehlerinjektion nachgestellt), fehlende Rechte auf dem FUSE-Laufwerk (ntfs-3g erzwingt keine Rechte, der Test wird dort übersprungen), Hardlinks bleiben nicht erhalten (jede Kopie ist eine eigene Datei). **Noch offen in der Engine:** Papierkorb und Wiederherstellen (Schritt 2), Journal und Aufräumen nach Absturz (Schritt 3). Die alten Direktfunktionen in `kit-fileops` bleiben, bis die Oberfläche auf die Engine umgestellt ist (Schritt 4).

**Stand (06.12.2026), Schritte 2 und 3 (Papierkorb, Journal):** `kit-fs` 0.7 hat `trash` (nur lesen: Papierkorb des Home-Ordners und `.Trash/<uid>`, `.Trash-<uid>` je Einhängepunkt, `.trashinfo` lesen und schreiben mit Prozent-Kodierung, Löschdatum, Listing mit Originalort, verwaisten Infos und `complete`-Flag nach R9). `kit-fileops` 0.5 hat in der Engine `Trash`, `Restore`, `Purge` und `EmptyTrash`: Der Papierkorb des Laufwerks wird gewählt (nur wenn Gerät und Einhängepunkt übereinstimmen, sonst der im Home-Ordner mit geprüfter Kopie), der Name wird über die Info-Datei (`O_EXCL`) reserviert, Wiederherstellen legt fehlende Ordner an und fragt bei Namenskonflikt wie beim Kopieren, `Purge`/`Restore`/`EmptyTrash` lehnen Pfade ab, die keinem Papierkorb gehören. Das Journal (`Journal`, `Engine::start_with`) schreibt jeden Auftrag atomar vor dem Start nach `~/.local/state/tablion/journal/` (Aufruf liegt bei der Anwendung), markiert ihn am Ende und behält die letzten 100 beendeten; ein Auftrag, dessen Eintrag nicht geschrieben werden kann, startet nicht. `Journal::recover` findet Aufträge toter Prozesse (PID plus Startzeit), entfernt deren `.tablion-tmp-<pid>-…` im Zielordner (oben nur in Ordnern mit dem Namen einer Quelle, darunter überall, Links nie gefolgt) und verwaiste Infos eines Papierkorb-Auftrags und meldet sie, bis `acknowledge` sie quittiert. **Nicht geprüft:** ein echter Absturz im laufenden Programm (nur ein Eintrag mit totem Prozess nachgestellt), Papierkorb auf einem Laufwerk ohne Schreibrecht im obersten Ordner (der Rückfall auf den Papierkorb im Home-Ordner ist nur über den Pfad für Laufwerke ohne `.Trash-<uid>` gedacht, nicht eigens getestet), die Datei `directorysizes` der Spezifikation (optional, wird nicht geschrieben), und dass andere Programme (Dolphin) unsere Einträge lesen. **Nicht gemacht:** Rückgängig (baut später auf dem Journal auf).

**Stand (06.12.2026), Schritt 4 (Oberfläche für Anlegen, Umbenennen, Duplizieren, Löschen):** `kit-fileview` 0.9 hat das Umbenennen im Feld (F2 oder langsamer zweiter Klick, Enter übernimmt, Esc verwirft, Name ohne Endung vorgewählt, ungültige oder vergebene Namen bleiben im Feld mit Hinweis) in Tabelle und Raster; `kit-fs` 0.8 liefert `ident` (Gerät, Inode) je Zeile. In Tablion: `app/src/fileops.rs` (die Aktionen mit Ziel und erwarteter Identität, R5), `app/src/jobs.rs` (Engine mit Journal unter `~/.local/state/tablion/journal/`, Fragen der Engine als Dialoge: Löschen mit Rückfrage, Konflikt, Fehler mit Wiederholen/Überspringen/Anhalten, Abschlussbericht bei Problemen, Hinweis auf unterbrochene Aufträge nach einem Absturz, Aufräumen im Hintergrund beim Start; Fortschritt in der Statusleiste, Klick bricht ab). Befehle `file.rename` (F2), `file.trash` (Entf), `file.delete` (Umschalt+Entf, Rückfrage mit „Abbrechen“ als Vorgabe), `file.duplicate` (Strg+D, „Beide behalten“), `file.newFolder` (Strg+Umschalt+N), `file.newFile` (Strg+N) und `job.cancel`, auch im Menü „Datei“. Neue Einträge heißen „Neuer Ordner“, „Neuer Ordner (2)“ … und bekommen sofort das Namensfeld. In `/tmp` und `/var/tmp` löscht „In den Papierkorb“ endgültig (mit Rückfrage), weil ein Papierkorb dort sinnlos ist. Ohne Auswahl tun die Befehle nichts. Tests kopflos: Anlegen mit Namensfeld, Duplizieren, Löschen nur nach Antwort Ja, Umbenennen auf einen vergebenen Namen ändert nichts. **Noch offen:** Hinweis in der Statusleiste für temporäre Ordner, Kontextmenü für Einträge, Verknüpfung anlegen, Tests für das Umbenennen im Feld in `kit-fileview` (Feld selbst nur kopflos über die Aktion geprüft, nicht mit der Maus im echten Fenster), Papierkorb als Ort (Spalten Originalort und Gelöscht am).

**Stand (06.12.2026), Schritt 5 (Zwischenablage):** Neu im Kit: `kit-clipboard` 0.1 (ohne Oberfläche). Formate: `text/uri-list` mit `application/x-kde-cutselection`, `x-special/gnome-copied-files` (sagt selbst „copy“ oder „cut“) und `text/plain` mit den Pfaden; Namen, die kein UTF-8 sind, überstehen den Weg (Prozent-Kodierung der Bytes), fremde Rechner und Webadressen werden übersprungen, Obergrenzen 8 MiB und 100 000 Einträge. Die Wayland-Anbindung läuft auf der Verbindung des Fensters (eigene Warteschlange, Datengerät, Tastatur, ein Thread, Weckruf per eventfd); `offer` kehrt sofort zurück und der Thread liest vor dem Setzen noch den Tastendruck ein, damit die Seriennummer stimmt; `read_files` hat eine Frist und gehört in einen Hintergrundauftrag. Strg+V kommt von winit nicht an, wenn nur Dateien (kein Text) in der Zwischenablage liegen; deshalb meldet `kit-clipboard` den Tastendruck selbst (`Event::PasteKey`, erkannt an Strg und der Taste an der Stelle von V; eine andere Tastenbelegung, die V verschiebt, wird nicht verfolgt). Kommt Strg+V doppelt an (von winit und vom Kit), zählt Tablion es innerhalb von 400 ms als einen. Daneben gibt es eine Zwischenablage im Prozess (`Clipboard::memory`) für Tests und als Rückfall, wenn das Fenster nicht unter Wayland läuft (der Nutzer erfährt es einmal in der Statusleiste). `kit-fileview` 0.10: ausgeschnittene Einträge werden abgeblendet (`set_dimmed`). In Tablion: Befehle `file.copy`, `file.cut`, `file.paste` (Strg+C/X/V, Menü „Bearbeiten“), Einfügen in den Ordner des fokussierten Panes mit Konfliktdialog der Engine; nach geglücktem Ausschneiden-Einfügen wird die Zwischenablage geleert und die Abblendung aufgehoben, ebenso wenn ein anderes Programm die Zwischenablage übernimmt. Tests (Kit 15, Tablion 5): Formate in alle Richtungen, Einfügen nach Kopieren, nach Ausschneiden, aus Fremdformat (Dolphin-Schnitt), „keine Dateien“, doppeltes Strg+V. **Nicht geprüft, weil nur im echten Fenster möglich:** der Austausch mit Dolphin und Nautilus in beide Richtungen (Prototyp bestätigte nur Kopieren aus dem Prototyp nach Dolphin, Test 11), Ausschneiden aus Dolphin (Test 14), die Seriennummer bei Kopieren per Menü ohne Tastendruck, Nachlauf bei langsamen Programmen. **Offen:** Papierkorb als Ort, Kontextmenü, Verknüpfung anlegen, Hinweis für temporäre Ordner.

**Stand (06.12.2026), Papierkorb als Ort:** Der Papierkorb ist kein Ordner, sondern der Ort `trash:///` (`kit_fs::trash::location()`). Abweichung vom Plan: statt eines `Location`-Enums in `tablion-core` steht der Name direkt in `TabState.folder` und im Verlauf; das alte Dateiformat bleibt gültig, es gibt kein neues Feld, und alles, was Pfade putzt oder den Elternordner bildet, kennt den Ort (`clean_path`, `History::parent`). Im Kit: `kit-fs` 0.9 (`Fs::load` liest `trash:///` auf einem eigenen Lane aus allen Papierkörben: Zeilen tragen den Originalnamen, `TrashMeta` mit Ablageort, Originalort, Löschdatum und Identität; der Pfad einer Zeile ist der Ablageort in `files`, damit Öffnen, Wiederherstellen und Löschen auf genau diesem Eintrag arbeiten; ein unvollständig gelesener Papierkorb ist `Incomplete` (R9); Beobachtung der Ordner `files` und `info` aller Papierkörbe, ein Ereignis für den Ort; `Fs::set_trashes` für Tests), `SortKey::Original`/`Deleted`, `kit-fileview` 0.11 (Spalten „Ursprünglicher Ort“ und „Gelöscht am“ ersetzen im Papierkorb das Änderungsdatum, abgeblendet geht weiter, kein Umbenennen im Papierkorb, nichts „über“ dem Papierkorb), `kit-pathbar` 0.3 (Papierkorb als ein Eintrag mit Symbol statt Brotkrumen, `trash:///` und `trash:/` eintippbar). In Tablion: Befehl `nav.trash` (Menü „Ansicht“), `file.restore` (Wiederherstellen, bei Namenskonflikt fragt die Engine), `file.trash`/`file.delete` im Papierkorb löschen endgültig (mit Rückfrage), `file.emptyTrash` (Rückfrage; nur bei vollständig gelesener Liste), `file.copy` geht, Umbenennen, Duplizieren, Ausschneiden, Neu und Einfügen sind dort aus. Der Ordner `~/.local/share/Trash` oder `…/files` eingetippt öffnet den Ort. Tab heißt „Papierkorb“. Tests: kit-fs 6 (mehrere Papierkörbe, geänderte Ablagenamen, Ordner im Papierkorb aufklappen, Sortierung nach Ort und Datum, fehlender und kaputter Papierkorb, Beobachtung), kit-fileview 2, kit-pathbar 1, Tablion 4 (Ansicht und gesperrte Befehle, Wiederherstellen, Löschen mit Rückfrage, Leeren). **Nicht geprüft (nur im echten Fenster):** das Aussehen der Spalten und der Pfadleiste, Papierkorb von Dolphin und anderen Laufwerken, Papierkorb auf einem eingehängten Laufwerk, Wiederherstellen an einen Ort, der inzwischen fehlt (Engine legt Ordner an, nur kopflos getestet).

**Fertig, wenn** alle Pflichtfälle aus [architektur.md, Abschnitt 10](architektur.md#10-tests) grün sind. Erst ab hier mit echten Daten benutzen.

### Phase 5 – Drag & Drop und Kontextmenüs (L)

- `kit-dnd` und `kit-clipboard` liegen hinter einer eigenen Schnittstelle, damit sie später durch winit (ab 0.31) ersetzt werden können.
- "Verknüpfen" (Alt) gibt es nur beim Ziehen innerhalb von Tablion; Wayland kennt zwischen Programmen nur Kopieren, Verschieben und Nachfragen.
- `kit-dnd` auf Basis von Phase 0: intern zwischen Panes, Tabs, Gruppen, Seitenleiste, Brotkrumen; extern in beide Richtungen.
- Alt = Link, Strg = kopieren, Umschalt = verschieben; ohne Taste: gleiches Dateisystem verschieben, sonst kopieren; von außen kopieren.
- Anzeige von Ziel und Aktion; Ark-Extraktion per Ziehen.
- Vollständiges Kontextmenü für Dateien und Papierkorb mit "Öffnen mit…" (`kit-xdg`).

**Stand (06.12.2026), Phase 5, Schritt 1 (Kontextmenü, „Öffnen mit…“):** Neu im Kit: `kit-xdg` 0.1 (ohne Oberfläche, ohne fremde Abhängigkeiten): Dateityp aus `mime/globs2` (Name, längster Treffer mit Gewicht), Ordner als `inode/directory`, sonst Blick in den Anfang der Datei (Text oder Binär, leere Datei); Programme aus den Desktop-Einträgen (`Name[de]`, `Exec` mit Feldcodes `%f %F %u %U %i %c %k %%`, `Hidden`, `NoDisplay`, `Terminal`) und `mimeapps.list` (Standard, Hinzugefügt, Entfernt) samt Oberklassen aus `subclasses` (ein Rust-Quelltext bietet auch die Texteditoren an); `launch` startet ohne zu warten. Auf diesem Rechner geprüft (`-- --ignored`): Textdatei → Kate, Ordner → Dolphin, Gwenview, Kate u. a. In Tablion: das Kontextmenü ist ein egui-Popup mit Untermenü (vorher eine Liste von Befehlen): Öffnen, In neuem Tab öffnen (nur mit Ordner in der Auswahl), „Öffnen mit“ (Programme werden beim Öffnen des Menüs in einem Hintergrundauftrag gesucht, bis dahin „Lädt …“, danach Liste oder „Kein Programm gefunden“; Grundlage ist die erste ausgewählte Datei), Ausschneiden/Kopieren/Einfügen, Pfad kopieren (Strg+Umschalt+C), Umbenennen, Duplizieren, Verknüpfung, Papierkorb, Löschen; im Papierkorb Öffnen, Wiederherstellen, Kopieren, Endgültig löschen, Leeren; auf freier Fläche Neu, Einfügen, Aktualisieren, Versteckte Dateien. „Einfügen“ ist im Menü ausgegraut, solange keine Dateien in der Zwischenablage liegen. Umschalt+F10 öffnet das Menü an der Mauszeigerposition. Die neuen Befehle `file.open`, `file.openTab`, `file.copyPath` stehen auch im Menü „Datei“. Der Hinweis für temporäre Ordner und „Verknüpfung anlegen“ aus Phase 4 waren schon da. **Nicht gemacht, Abhängigkeit fehlt:** Kürzel im Menü neben den Einträgen (braucht `Context::shortcut` in `kit-app`, nicht abgesprochen); die Menütaste (egui 0.36 kennt sie nicht, erst ab 0.38); Symbole der Programme (Symbolthema-Suche fehlt); „Anderes Programm…“ mit Auswahl aller Programme; „Eigenschaften“. **Nicht geprüft (nur im echten Fenster):** Aussehen des Menüs und des Untermenüs, Start eines Programms aus dem Menü, Programme mit `Terminal=true` (werden nicht angeboten), Flatpak-Einträge mit `DBusActivatable`. Tests: Kit 5 (+1 mit `--ignored`), Tablion 5 neu (Programme für Datei und Ordner, Menü fragt und zeigt, Einfügen folgt der Zwischenablage, Öffnen und „In neuem Tab“).

**Stand (06.12.2026), Phase 5, Schritt 2 (Ziehen innerhalb von Tablion):** Neu im Kit: `kit-dnd` 0.1 (Nutzlast aus Einträgen mit Gerät und Inode, Aktion aus den Tasten: Alt verknüpft, Strg kopiert, Umschalt verschiebt, ohne Taste verschiebt auf demselben Laufwerk und kopiert sonst; Ziele melden sich per `offer`, die Anwendung ruft einmal je Frame `end_frame` und bekommt den `Drop`; Hinweis am Zeiger mit Name oder Anzahl, Aktion und Ziel, „Hier nicht möglich“ mit gesperrtem Zeiger; Esc bricht ab). `kit-fileview` 0.13 (Ziehen aus Tabelle und Raster, ein nicht ausgewählter Eintrag wird beim Ziehen ausgewählt; Ordnerzeile oder gezeigter Ordner als Ziel mit Markierung; Rollen am Rand; im Papierkorb aus), `kit-pathbar` 0.4 (Brotkrumen als Ziele), `kit-workspaces-view` 0.2 (Tabs und Gruppen nehmen Dateien in ihren Ordner; ruht der Zeiger 0,7 s auf einem verdeckten Tab oder einer Gruppe, kommt sie nach vorn), `kit-fs` 0.10 (`device`). In Tablion: `FileAction::Transfer` (Verschieben oder Kopieren mit erwarteter Identität, R5), Verknüpfen über das vorhandene `Link`; „ohne Taste“ wird in einem Hintergrundauftrag entschieden (Gerät des Ordners gegen Gerät der Einträge, Unklares kopiert). Die Zwischenablage bleibt unberührt. Tests: Kit 5 (`kit-dnd`), 2 (Tabelle: Ziehen auf Ordner, Auswahl, Strg), 1 (`kit-fs`); Tablion 2 (Verschieben ohne Taste, Kopieren und Verknüpfen). Der unzuverlässige Test für „Verknüpfung anlegen“ aus Phase 4 ist behoben. **Nicht gemacht:** Ordner öffnen sich beim Verweilen nicht von selbst (Aufklappen im Ziehen), Ziehen auf die Seitenleiste (gibt es erst in Phase 6), Ablegen auf den Papierkorb als Löschen. **Nicht geprüft (nur im echten Fenster):** Aussehen von Hinweis und Markierungen, Rollen am Rand, Ziehen im Raster (nur übersetzt, kein Test), Ziehen von Tabs und Gruppen auf Dateien. **Offen für Schritt 3:** Ziehen zu anderen Programmen und von ihnen, Ark.

**Stand (06.12.2026), Phase 5, Schritt 3 (Ziehen zu und von anderen Programmen):** `kit-clipboard` 0.2 nimmt die Datenübertragung per Ziehen auf derselben Wayland-Anbindung mit (`Clipboard::connect_window`, ein Datengerät für Zwischenablage und Ziehen). Hinein: Dateien (`text/uri-list`, GNOME-Format) und Ark-Archive (`application/x-kde-ark-dndextract-*`) werden angenommen, alles andere zeigt der Compositor als nicht ablegbar; Position und gewählte Aktion kommen als `Event::DragOver`, das Lesen beim Ablegen läuft in einem Thread, `Event::Dropped` trägt Dateien oder Ark-Dienst und -Pfad. Wo Tablion keinen Ort für die Dateien hat, sagt es dem anderen Programm „nein“ (`accept_drop`). Von außen ohne Taste wird kopiert, sonst gilt die Aktion des Compositors; ein Verschieben führt Tablion selbst aus und meldet dem Quellprogramm nichts als „fertig“, damit es nicht noch einmal löscht. Ark: `kit_clipboard::extract_ark` ruft `org.kde.ark.DndExtract.extractSelectedFilesTo` über `busctl` auf (in einem Hintergrundauftrag, Meldung vorher und nachher). Hinaus: verlässt eine Ziehbewegung das Fenster, übergibt `kit_dnd::leaving` die Dateien an `Clipboard::start_drag` (Kopieren oder Verschieben, das Zielprogramm entscheidet). `kit-dnd` zeigt den Hinweis und nimmt für die Ablageorte die vom Fenstersystem gemeldete Zeigerposition statt der Mausposition (`kit_dnd::pointer`); `kit-fileview`, `kit-pathbar` und `kit-workspaces-view` nutzen sie. Tests: Kit 2 (Speicher-Zwischenablage, Ark-Namen), `kit-dnd` 2 (von außen, Verlassen), Tablion 3 (Kopieren und Verschieben von außen, Anzeige bis Verlassen, Hinausziehen). **Nicht geprüft, weil nur mit Maus und anderen Programmen möglich:** das gesamte Ziehen im echten Fenster (aus Dolphin, Firefox, Ark; zu Dolphin und in ein Upload-Feld), die Seriennummer des Tastendrucks, ob KWin ohne Ziehsymbol sinnvoll zeigt, was gezogen wird, und ob nach dem Hinausziehen die Maus im Fenster sofort normal arbeitet (Test 9 des Prototyps ist die Vorlage). **Nicht gemacht:** ein Ziehsymbol für das Hinausziehen (braucht `wl_shm` und eine Zeichnung des Symbols), Verknüpfen zwischen Programmen (das Protokoll kennt es nicht), Ziehen von Text oder Bildern.

**Phase 5 ist damit bis auf die Prüfung im echten Fenster umgesetzt.**

### Phase 6 – Seitenleiste, Laufwerke, Systemintegration (M–L)

- Navigator: Orte (XDG), Laufwerke, eigene Favoriten (auch bisherige lokale Einträge der Gruppe "Cloud"); Favoriten per Ziehen; umbenennen, Icon, ausblenden, sortieren, auf-/zuklappen.
- Laufwerke mindestens wie bisher (`/`, `/mnt`, `/media`, `/run/media`), automatisch aktualisiert; Einhängen/Auswerfen als Verbesserung.
- Einzelinstanz, Argumente (Pfade und `file://`, relative Pfade vor dem Weiterreichen absolut machen).
- Standard-Dateimanager setzen, `.desktop` mit `%U`.

**Stand (10.12.2026), Phase 6, Schritt 1 (Seitenleiste mit Orten und Favoriten):** Reihenfolge der Phase: 1 Seitenleiste, 2 Laufwerke (`kit-volumes`, neu im Kit, `busctl`/`udisksctl` statt D-Bus-Bibliothek), 3 Einzelinstanz (`kit-instance`, neu im Kit), 4 Standard-Dateimanager und `.desktop`. Schritt 1 liegt vollständig in Tablion, ohne Kit-Änderung. `tablion-core::places`: Modell (`Places`, Gruppen „Orte“, „Favoriten“, „Laufwerke“; Einträge mit Ziel, eigenem Namen, Symbol, ausgeblendet; Trennlinien), `UserDirs` (liest `~/.config/user-dirs.dirs`, sonst englische Namen), `PlacesStore` (`places.json`, Version 1, defekte Datei bleibt erhalten, neuere Version wird nie überschrieben). Einträge haben Laufzeit-IDs, keine Zeilennummern (R2). Musik, Bilder und Videos sind zuerst ausgeblendet. `app/src/places.rs`: Ansicht „Orte“ in der Seitenleiste des Kits: Klick öffnet im aktiven Pane, Mittelklick im neuen Tab, aktueller Ordner markiert; Gruppen auf- und zuklappen; Kontextmenü je Eintrag (öffnen, umbenennen im Eintrag, Symbol aus 14 Symbolen, ausblenden bzw. entfernen) und je Gruppe (aktuellen Ordner hinzufügen, Trennlinie, Ausgeblendete wieder zeigen, Gruppe ausblenden); Reihenfolge per Ziehen mit Einfügelinie; Ordner aus einem Pane auf Kopf oder Streifen der Favoriten werden Favoriten, Dateien auf einen Eintrag werden dorthin verschoben, kopiert oder verknüpft (das Ziehen auf die Seitenleiste aus Phase 5). Gespeichert wird nach 0,6 s Ruhe im Hintergrund (Spur „save“) und beim Beenden. Zwölf eigene Symbole in `app/icons/`. Tests: Kern 8 (Modell, Pfade, Speichern), Tablion 6 (Klick, Mittelklick, Einklappen und Speichern, Umbenennen, Favoriten, Verschieben, Symbole zeichnen). **Nicht geprüft (nur im echten Fenster):** Aussehen und Abstände, Symbole in kleiner Größe, Einfügelinie beim Ziehen, Ziehen von Ordnern auf die Favoriten. **Nicht gemacht:** Übernahme der alten `navigator.json` (Phase 7, `tablion-import`), Favoriten per Ziehen aus anderen Programmen, Ablegen auf den Papierkorb, Symbolauswahl mit Dateien (`kit-dialogs`), ausgeblendete oder umbenannte Laufwerke speichern (kommt mit Schritt 2).

**Stand (10.12.2026), Phase 6, Schritt 2 (Laufwerke):** Neu im Kit: `kit-volumes` 0.1 (nur `serde_json`; `parse_mountinfo` nimmt `/` und alles unter `/mnt`, `/media`, `/run/media` ohne Pseudo-Dateisysteme, `parse_lsblk` liest Bezeichnung, Dateisystem, Größe und „wechselbar“ aus `lsblk -J`, `volumes` führt beides zusammen: Art Wurzel, Fest, Wechselbar oder Netz; eingesteckte, nicht eingehängte Wechseldatenträger kommen dazu; `Scanner` liest die Einhängetabelle und startet `lsblk` nur bei Änderung oder alle 20 s; `mount`, `unmount`, `eject` über `udisksctl`, ohne Rückfrage). Im Beispiel `cargo run -p kit-volumes --example list` läuft es auf dieser Maschine. In Tablion: Hintergrundauftrag alle 3 s (Spur `volumes`, erst ab dem Fenster, nicht in Tests), Gruppe „Laufwerke“ mit Symbol je Art (Platte, Stick, Wolke), Bezeichnung als Name, `/` heißt „Dateisystem“. Ein Klick auf ein nicht eingehängtes Laufwerk hängt es ein und zeigt es dann; Kontextmenü: Einhängen, Aushängen, Auswerfen (Aushängen und Abschalten der Platte); Rückmeldung in der Statusleiste. Umbenennen, Symbol und Ausblenden von Laufwerken werden gespeichert (je Einhängepunkt oder Gerät); ein abgezogenes Laufwerk behält das unsichtbar. Laufwerke sind nie Favoriten und nicht entfernbar. Tests: Kit 7, Kern 1 neu, Tablion 3 neu. **Nicht geprüft (nur mit echten Laufwerken):** Einhängen, Aushängen und Auswerfen mit `udisksctl` (nur die Auswertung der Ausgabe ist getestet), Verhalten beim Abziehen eines Sticks. **Zu wissen:** Einzelne fest verbaute SATA-Platten melden `hotplug` und gelten dann als „wechselbar“; sie bieten „Auswerfen“ an und erscheinen, wenn sie nicht eingehängt sind. Eine Laufwerksübersicht als eigene Ansicht (`drives-overview.md`) bleibt nach 1.0.


**Stand (10.12.2026), Phase 6, Schritt 3 (Einzelinstanz und Argumente):** Neu im Kit: `kit-instance` 0.1 (nur Standardbibliothek). Die erste Instanz lauscht auf einem Unix-Socket `$XDG_RUNTIME_DIR/tablion.sock` (Rechte 0600; ohne die Variable eine Datei im Temp-Ordner), ein späterer Start schickt seine Pfade (Bytes, nicht nur Text) und beendet sich. Ein von einem Absturz übrig gebliebener Socket wird übernommen; schlägt beides fehl, startet das Programm ohne Einzelinstanz (zweites Fenster statt keines). `paths_from_args` macht Pfade absolut (vor dem Weiterreichen, die erste Instanz hat einen anderen Arbeitsordner), löst `.` und `..` nach dem Text auf, dekodiert `file://` (auch `localhost`, nicht fremde Rechner), ignoriert Optionen und beachtet `--`. `folder_of`: Datei → ihr Ordner, Fehlendes → nächster vorhandener Ordner. In Tablion: mehrere Argumente öffnen je einen Tab (vorher nur das erste); eine Anfrage an die laufende Instanz öffnet die Ordner als Tabs und holt das Fenster per `ViewportCommand::Focus` nach vorn. Tests: Kit 6, Tablion 1. Im echten Lauf geprüft: zweiter Start endet sofort mit Code 0, übrig gebliebener Socket wird übernommen. **Nicht geprüft / bekannt:** ob KWin das Fenster wirklich nach vorn holt (ohne Aktivierungs-Token blinkt es unter Wayland womöglich nur in der Leiste, siehe Phase 0; `XDG_ACTIVATION_TOKEN` wird noch nicht weitergereicht), Start aus Dolphin mit mehreren Ordnern. Bei SIGTERM bleibt die Socket-Datei liegen (harmlos, wird übernommen).


**Stand (10.12.2026), Phase 6, Schritt 4 (Standard-Dateimanager, `.desktop`) – Phase 6 damit umgesetzt:** `packaging/tablion.desktop` ist der Desktop-Eintrag (`Exec=tablion %U`, `MimeType=inode/directory;`, Kategorie FileManager, `StartupNotify`, deutsche Texte); dieselbe Datei installiert später das RPM. `tablion-core::desktop` setzt für den Eintrag, den Tablion selbst anlegt, den Pfad des laufenden Programms ein (mit Anführungszeichen bei Leerzeichen). Kit: `kit-xdg` 0.2 mit `with_default` (setzt das Programm an die erste Stelle von `[Default Applications]`, nimmt es aus `[Removed Associations]`, lässt alles andere samt Kommentaren stehen), `set_default` (schreibt `mimeapps.list` des Nutzers atomar) und `install_entry` (Eintrag nach `~/.local/share/applications`, nur wenn sich der Text ändert). Befehl `app.defaultManager` im Menü „Datei“ („Tablion zum Standard-Dateimanager machen“): in einem Hintergrundauftrag; legt den Eintrag an, wenn das System keinen `tablion.desktop` kennt, und setzt `inode/directory`; Rückmeldung in der Statusleiste. Tests: Kit 3 neu, Tablion 2 neu (inklusive Wiederholung ohne Änderung und `%U` mit Leerzeichen im Programmpfad). **Nicht gemacht / nicht geprüft:** der Befehl wurde nicht gegen die echte Einstellung des Nutzers ausgeführt (er ändert sie); `desktop-file-validate` meldet für `packaging/tablion.desktop` keinen Fehler; ob Dolphin, Firefox („Im Ordner anzeigen“) und `xdg-open` danach Tablion starten, ist offen. `org.freedesktop.FileManager1` (D-Bus, „Im Ordner zeigen“ aus Browsern) fehlt und ist nicht im Plan. Der Eintrag zeigt bei Entwicklungsläufen auf `dist/…/tablion`; erst das RPM legt ihn systemweit mit festem Pfad an. Offen aus Phase 6: Aktivierungs-Token für das Nachvornholen (siehe Schritt 3).


### Phase 7 – Werkzeuge und Einstellungen (L)

- Rekursive Namenssuche mit Abbruch und fortlaufenden Ergebnissen.
- Archive: zip, tar(.gz/.bz2/.xz), gz, bz2, xz entpacken; zip und tar erzeugen; Schutz gegen Pfadausbruch.
- Batch-Umbenennen: Platzhalter, Regex-Modus, `{month_name_de:gN}`, Vorschau (aller Dateien).
- Eigenschaften: Allgemein, Berechtigungen, Standardprogramm ändern (erst bei OK/Anwenden).
- Einstellungen (Liste unten), Über-Dialog, Sprache umschalten, Session exportieren/importieren, Werkseinstellung.
- `tablion-import`: Übernahme aus der Python-Version.
- RPM-Paket mit den Lizenztexten aller Bestandteile.

**Stand (11.12.2026), Phase 7, Schritt 1 (Namenssuche):** Reihenfolge der Phase: 1 Namenssuche, 2 Archive, 3 Batch-Umbenennen, 4 Eigenschaften, 5 Einstellungen mit Über-Dialog, Sprache, Session-Export und Werkseinstellung, 6 `tablion-import`, 7 RPM. Schritt 1 liegt vollständig in Tablion, ohne Kit-Änderung. `tablion-core::search`: Suche ohne Oberfläche (`run` mit Abbruchprüfung je Eintrag und Trefferpaketen zu 200 Stück oder 120 ms; Teil des Namens ohne Beachtung der Schreibweise, mit `*` oder `?` muss das Muster zum ganzen Namen passen; Ordner und Dateien; Links werden nie verfolgt (R7), versteckte Einträge und Ordner nur bei eingeschalteten versteckten Dateien; ab `/` bleiben `proc`, `sys`, `dev`, `run` aus; höchstens 100 000 Treffer, dann `limited`; nicht lesbare Ordner werden gezählt und die ersten 20 mit Grund genannt, R9). `app/src/search.rs`: Suchleiste und Trefferliste im Pane (Strg+F, Befehl `nav.search`, auch im Menü „Ansicht“): Enter oder „Suchen“ startet einen Hintergrundauftrag (Spur `search`), „Anhalten“ bricht ab, die Treffer erscheinen fortlaufend; Antworten einer älteren Suche werden verworfen (R3), Treffer haben keine Zeilennummern (R2). Liste mit Name, Symbol und Ordner relativ zum Start, Auswahl (Klick, Strg, Umschalt, Pfeile, Pos1/Ende, Strg+A), Doppelklick oder Enter öffnet (ein Ordner wird betreten, mehrere in Tabs, Dateien mit ihrem Programm), Kontextmenü „Öffnen“, „Im Ordner anzeigen“, „Pfad kopieren“; Esc oder × schließen. Die Suche endet bei jedem Ortswechsel und gibt es im Papierkorb nicht. Solange Treffer stehen, tun alle Dateibefehle außer `file.open` und `file.copyPath` nichts und `targets()` ist leer, damit nichts auf der verdeckten Ordnerauswahl arbeitet (R5). Statusleiste zeigt Treffer und Auswahl. Tests: Kern 6 (Teilwort, Muster, versteckt, Link-Schleife, Abbruch und fehlender Ordner, Pakete), Tablion 6 (Suche, gesperrte Dateibefehle, Ordnertreffer, Ortswechsel, Papierkorb, versteckte Ordner, Befehl im Fenster). **Nicht geprüft (nur im echten Fenster):** Aussehen und Abstände der Leiste und Liste, Tastaturfluss zwischen Textfeld und Liste, Kontextmenü auf einer Zeile, Suche in einem sehr großen Baum (nur Pakete getestet). **Nicht gemacht:** Treffer ausschneiden, kopieren, löschen oder ziehen (bewusst gesperrt), Suche nach Inhalt, Suche über mehrere Ordner, Sortieren der Treffer (sie stehen in der Reihenfolge des Durchlaufs).

**Stand (11.12.2026), Phase 7, Schritt 2 (Archive über Fremdprogramme, `kit-tools`):** Abweichung vom Plan: Tablion packt und entpackt nicht selbst, sondern übergibt die Auswahl an ein Programm (zuerst Ark). Es gibt dafür eine allgemeine Einrichtung: neu im Kit `kit-tools` 0.1 (ohne Oberfläche; Abhängigkeiten nur `kit-session`, `serde`, `serde_json`). Eine *Funktion* ist ein Name, den die Anwendung wählt (`archive.extractHere`); ein *Anbieter* ist ein Programm mit einem Befehl je Funktion, geschrieben als Liste von Argumenten mit Platzhaltern (`{files}` wird zu einem Argument je Pfad, `{dest}` u. a. auch mitten in einem Argument), nie als Text für eine Shell: Leerzeichen, Anführungszeichen und Nicht-UTF-8-Bytes bleiben ein Argument, ein Pfad mit führendem `-` wird abgelehnt. `Registry::resolve`: gewählter Anbieter, sonst der erste installierte; ein gewählter, aber fehlender Anbieter wird gemeldet und nicht still ersetzt. `Config` (`tools.json`, Version 1, atomar mit drei Generationen, defekte Datei bleibt als Kopie, neuere Version wird nie überschrieben) speichert nur Abweichungen: Wahl je Funktion, eigene Anbieter, geänderte Befehle eingebauter Anbieter. `find_program` sucht im `PATH`, `run` wartet, liefert Exit-Code und die ersten 4 KiB von `stderr` und liest den Rest weg. In Tablion: `tablion-core::tools` (Funktionen, Anbieter Ark, Endungen für Archive, `Tools::available`/`run`; das gefundene Programm wird mit dem vollen Pfad gestartet) und in `app/` die Befehle `archive.extractHere` (Hier entpacken), `archive.extractTo` (Entpacken nach …, Ark fragt selbst nach dem Ordner), `archive.compress` (Packen …, Ark fragt nach Name und Format), `archive.compressZip`, `archive.compressTarGz`, im Menü „Datei“ und im Kontextmenü (Entpacken nur bei Archiven in der Auswahl). Sie sind nur freigegeben, wenn Dateien (bzw. Archive) ausgewählt sind, kein Papierkorb und keine Suche offen ist und ein Anbieter installiert ist (Prüfung einmal beim Start auf einem Hintergrundauftrag). Der Start läuft auf einem Hintergrundauftrag; die Statusleiste meldet Ende, Fehler (mit erster Zeile von `stderr`), fehlendes Programm oder unbrauchbaren Befehl. Neue Dateien erscheinen über die Ordnerbeobachtung. Mit Ark an diesem Rechner ausprobiert (ohne Anzeige, `QT_QPA_PLATFORM=offscreen`): `--add-to`, `--batch --add --autofilename zip|tar.gz --changetofirstpath` und `--batch --autodestination --autosubfolder` erzeugen bzw. entpacken wie erwartet. Tests: Kit 8, Kern 3 (Endungen, Befehle Ark, Attrappe als Anbieter mit Argumenten und Exit-Code), Tablion 1 (Freigabe nach Auswahl, Suche sperrt). **Nicht geprüft:** das Verhalten von Ark im echten Fenster (schließt sich der Stapeldialog nach Erfolg selbst? Ohne Anzeige blieb Ark bei Konflikten und fehlenden Archiven offen, der Auftrag wartet dann bis zum Schließen), `--batch --dialog` für „Entpacken nach …“ (ob Ark den Ordnerdialog zeigt), die Ark-Befehle in der Statusleiste bei langen Aufträgen. **Offen für Schritt 5 (Einstellungen):** Seite „Externe Programme“ (Funktion, Anbieter, gefunden oder nicht, Befehl bearbeiten, eigene Anbieter, Testknopf, Zurücksetzen); dafür braucht `kit-settings`/`kit-app` Listen und eigene Seiten (Kit-Änderung nach Absprache). Bis dahin lässt sich `~/.config/tablion/tools.json` von Hand bearbeiten. `{dest}` ist im Modell vorgesehen, wird aber erst genutzt, wenn Tablion einen eigenen Ordnerdialog hat (`kit-dialogs`).

**→ Version 1.0 (Parität lokal)**

### Nicht im Umfang: Remote

OneDrive, Remote-Clouds, Dateizuordnungen für Remote-Dateien und die Office-Web-Bearbeitung werden vorerst weder gebaut noch vorbereitet. `Location` bleibt ein Enum, damit sich der Bereich später ergänzen lässt. Eingebundene Netzlaufwerke (NFS, SMB, FUSE) sind normale lokale Pfade und bleiben unterstützt.

## 5. Paritätsliste Einstellungen

| Schlüssel (alt) | Standard | Phase |
| --- | --- | --- |
| `language_preference` | system / de / en | 1 |
| `visible_file_tree_columns`, `show_hidden_files` | alle / aus | 2 |
| `group_creation_behavior` | `default_tab` / `copy_tabs` | 3 |
| `middle_click_new_tab_behavior` | Hintergrund / Vordergrund | 3 |
| `show_group_tab_close_icons`, `show_file_tab_close_icons` | aus | 3 |
| `application_double_click_behavior` | Starten / Editor (soll auch beim Doppelklick gelten) | 7 |
| `tablion_editor` (+ Umgebungsvariable `TABLION_EDITOR`) | leer | 7 |

Tastenkürzel wie bisher: F5, Strg+G, Strg+N, Strg+Umschalt+N, Strg+D, Entf, Umschalt+Entf, Strg+C/X/V, Strg+H, F2, Enter, Esc, Strg+Mausrad, Beenden.

## 6. Datenübernahme

| Quelle | Inhalt |
| --- | --- |
| `~/.config/Tablion/Tablion/editor_settings.json` | Einstellungen |
| `~/.config/Tablion/Tablion/navigator.json` | Seitenleiste |
| `~/.local/state/Tablion/Tablion/session.json` | Gruppen und Tabs (`version: 1`) |

Auch exportierte Bündel (`tablion-session-bundle`, Version 1) einlesen. Die alten Dateien werden nur gelesen. Remote-Tabs, Remote-Einstellungen und Remote-Verbindungen werden nicht übernommen.

## 7. Bewusst anders als bisher

**Fehler, die nicht nachgebaut werden:** Operationen auf dem Symlink-Ziel; Sortieren nach Anzeigetext; vorhandene Ziele still überspringen; dauerhaftes Löschen beim Abbrechen des Umbenennens; Dateiauswahl geht beim Sitzungsladen verloren; Standardprogramme bis zum Neustart zwischengespeichert; gewähltes Icon-Theme ohne Wirkung; Desktop-Eintrag ohne `%U`.

**Stand (06.12.2026), Kontextmenü, Verknüpfung, Papierkorb-Schaltfläche, Hinweis für temporäre Ordner:** `kit-fileview` 0.12 meldet die Maustaste rechts als `TableEvent::Context(Position)` (Tabelle und Raster; ein nicht ausgewählter Eintrag unter dem Zeiger wird ausgewählt, auf freier Fläche wird die Auswahl aufgehoben). Tablion zeigt dann ein Menü an dieser Stelle, das nur Befehle in die Warteschlange legt und sie nach `Pane::enabled` sperrt: auf einem Eintrag Ausschneiden, Kopieren, Einfügen, Umbenennen, Duplizieren, Verknüpfung anlegen, In den Papierkorb, Löschen; auf freier Fläche Neuer Ordner, Neue Datei, Einfügen; im Papierkorb Wiederherstellen, Kopieren, Löschen, Papierkorb leeren. Neuer Befehl `file.link` (Menü „Datei“): symbolische Links im Ordner, Name bei Konflikt „beide behalten“, im Papierkorb aus. Neue Schaltfläche `nav.trash` neben „Auf“. Die Statusleiste meldet „Temporärer Ordner“ in `/tmp` und `/var/tmp` (dort löscht „In den Papierkorb“ endgültig). Tests: Tablion 2 neu (Verknüpfung, Menüeinträge je Ort samt Hinweis), kit-fileview 1 neu. **Nicht geprüft (nur im echten Fenster):** Aussehen und Lage des Menüs (Platz am Fensterrand, Schließen per Klick daneben), Tastaturbedienung des Menüs, Menütaste.

**Stand (06.12.2026), Schritt 6 (Warteschlange und Fortschritt):** Ein Klick auf den Fortschritt in der Statusleiste bricht nichts mehr ab, sondern öffnet das Fenster „Vorgänge“ (Befehl `job.panel`, auch im Menü „Datei“). Es zeigt jeden Auftrag mit Balken (nach Bytes, sonst nach Dateien; ohne bekannte Größe animiert), dem Eintrag in Arbeit, „x von y“, Geschwindigkeit und Restzeit (aus dem Mittel seit Beginn der Arbeit, erst nach einer Sekunde) und je Auftrag den Knöpfen Pausieren/Fortsetzen und Abbrechen. Die Warteschlange der Engine (ein Auftrag läuft, die übrigen warten, in der Statusleiste „+n“) ist darin sichtbar; „Laufende Vorgänge abbrechen“ bleibt im Menü. Konflikt-, Fehler- und Abschlussdialoge waren schon in Schritt 4 da und bleiben unverändert. Tests: 2 neue (Restzeit-Text ohne Panik bei NaN und unendlich, Anzeige eines Auftrags). **Nicht geprüft (nur im echten Fenster):** Lage und Aussehen des Fensters, Pausieren und Fortsetzen eines großen Kopierauftrags von Hand (Engine-Tests decken die Pause ab, nicht die Knöpfe).

**Nicht übernommen (toter oder halbfertiger Code):** wirkungsloses Filterfeld in den Einstellungen, ausgeblendete globale Navigationsleiste, ungenutzte KDE-Meta+E-Funktion.

**Verbesserungen, in den Phasen enthalten:** Konfliktdialog, abbrechbarer Fortschritt, Vorwärts-Navigation, übliche Kürzel (Strg+T/W/L/F, Alt+Pfeile, Rücktaste).

**Nach 1.0:** Rückgängig, Thumbnails, zusätzliche Spalten, Laufwerksübersicht (`documentation/drives-overview.md`), Terminal im Ordner (Kit-Modul vorhanden).

## 8. Weitere Risiken

| Risiko | Gegenmaßnahme |
| --- | --- |
| Eigene Dateiansicht wird aufwendiger als gedacht (egui liefert keine fertige) | früh mit großen Ordnern testen; Auswahlmodell ohne UI |
| Barrierefreiheit und Eingabemethoden (IME) in selbst gezeichneten Listen | in Phase 2 prüfen |
| Kit-Änderungen brechen andere Anwendungen aus dem Kit | Erweiterungen mit Standardverhalten, Version erhöhen, Kit-Tests |
| Verbindung zweier Datenschreiber (alte und neue Version) | eigene Ordner `tablion`, Import nur lesend |
