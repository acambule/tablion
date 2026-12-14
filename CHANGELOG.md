# Änderungen

Je Version ein Abschnitt, die neueste oben. Diese Datei wird in Tablion unter „Info → Changelog“ angezeigt; die englische Fassung steht in `CHANGELOG.en.md`.

## 1.0.2 – 14.12.2026

- Kopieren und Einfügen in der Dateiliste und in Textfeldern (Pfadleiste, Umbenennen, Suche) auch mit Strg+Einfg und Umschalt+Einfg.

## 1.0.1 – 13.12.2026

- Icons von Tab-Gruppen und in der Seitenleiste lassen sich einfärben.
- Das Fenster „Einstellungen“ lässt sich an der unteren rechten Ecke vergrößern; die Größe bleibt gemerkt.

## 1.0.0 – 12.12.2026

Tablion wurde in Rust vollständig neu geschrieben. Die wichtigsten Punkte:

### Dateien ansehen und suchen

- Ansichten Details (mit aufklappbarem Baum), Symbole und Kompakt, Zoom von 50 bis 300 %.
- Pfadleiste mit Brotkrumen und Eingabe, Namenssuche im Ordnerbaum.
- Auch große und langsame Ordner blockieren die Oberfläche nicht; Änderungen erscheinen von selbst.

### Tabs, Gruppen, Teilung

- Tabs anheften und zwischen Gruppen verschieben, Fenster in bis zu vier Bereiche teilen.
- Die Sitzung wird laufend gesichert und auch nach einem Absturz wiederhergestellt.

### Dateioperationen

- Kopieren, Verschieben, Löschen und Umbenennen im Hintergrund mit Fortschritt, Pause, Abbruch und Rückfrage bei Konflikten.
- Papierkorb als eigener Ort mit Wiederherstellen.
- Mehrere Dateien auf einmal umbenennen, mit Vorschau.
- Archive packen und entpacken über Ark.

### Zusammenspiel mit dem System

- Zwischenablage und Ziehen von und zu anderen Programmen unter Wayland.
- „Öffnen mit“, Eigenschaften, Standard-Dateimanager.
- Das RPM ersetzt das Paket der Python-Version (`tablion-file-manager`).
- Laufwerke einhängen, aushängen und auswerfen.

### Oberfläche

- Seitenleiste mit Orten, Favoriten, Remote und Laufwerken; Einträge lassen sich ein- und ausblenden, mit F2 umbenennen und mit eigenen Symbolen versehen.
- Die Gruppe „Remote“ nimmt Ordner aus synchronisierten Quellen auf (etwa OneDrive oder Dropbox).
- Neu aufgebaute Einstellungen, Kontextmenüs zum Anpassen, Systemschrift aus KDE.
- Icon-Pakete: wählen, herunterladen und einzelne Symbole zuordnen.
- Deutsch und Englisch.
- Übernahme von Sitzung, Seitenleiste und Einstellungen der bisherigen Version; die Ordner der Gruppe „Cloud“ kommen nach „Remote“.
