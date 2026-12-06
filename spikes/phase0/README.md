# Phase 0 – Machbarkeitstest

Wegwerf-Prototyp: Kann ein egui-Fenster mit anderen Programmen Dateien austauschen? Er ist nicht Teil der Anwendung. Empfangene Dateien werden nur angezeigt, nie kopiert, verschoben oder gelöscht.

```sh
./run.sh
```

Alles Beobachtete steht unten im Fenster und in `phase0-wayland.log` (jeder Start überschreibt die Datei). Das Log enthält die Pfade der Dateien, die du hineinziehst, und den Inhalt der Zwischenablage, wenn du ihn anzeigen lässt. Es wird nicht eingecheckt.

Die Testdateien liegen in `~/.cache/tablion-phase0/testdateien` und werden beim Start angelegt. Darunter ist ein Symlink.

## Testliste (Wayland)

Ergebnisse vom 06.12.2026. Phase 0 gilt als bestanden.

| Nr. | Schritt | Erwartung | Ergebnis |
| --- | --- | --- | --- |
| 1 | Aus Dolphin eine Datei auf die Zeile "Bilder" ziehen | Zeile leuchtet unter der Maus; "abgelegt auf Bilder"; Pfad im Log | ok |
| 2 | Dasselbe mit gedrückter Strg- bzw. Umschalttaste | "Aktion vom Compositor" wechselt zwischen Copy und Move | ok (Kopieren und Verschieben) |
| 3 | Mehrere Dateien, darunter ein Symlink | alle Pfade, beim Link "Link: Some(true)" | offen |
| 4 | Aus Firefox/Chrome ein Bild oder einen Download hineinziehen | Formate und Inhalt im Log | offen |
| 5 | Aus Ark eine Datei aus einem Archiv hineinziehen | Formate im Log (für die Ark-Unterstützung) | abgelehnt, nur Ark-eigene Formate |
| 6 | Testdatei aus dem Prototyp in einen Dolphin-Ordner ziehen | Dolphin bietet Kopieren/Verschieben an und führt es aus | ok, auch Verschieben |
| 7 | Testdatei in ein Upload-Feld im Browser ziehen | Datei wird angenommen | offen |
| 8 | Testdatei auf den Desktop ziehen | wie 6 | offen |
| 9 | Nach 6–8 sofort wieder im Prototyp klicken und ziehen | Maus verhält sich normal, nichts "klebt" | ok laut Log (mehrfaches Ziehen) |
| 10 | Testdatei innerhalb des Fensters auf eine Zeile ziehen, einmal mit, einmal ohne Haken "erst beim Verlassen" | ohne Haken: Zeile leuchtet und nimmt an | eigenes Ziehen wird vom Fenster angenommen |
| 11 | "Alle kopieren" (oder Strg+C), in Dolphin einfügen | Dateien werden kopiert | ok (Strg+C) |
| 12 | "Alle ausschneiden" (oder Strg+X), in Dolphin einfügen | Dateien werden verschoben | offen |
| 13 | In Dolphin kopieren, im Prototyp Strg+V | Formate und Pfade im Log | offen |
| 14 | In Dolphin ausschneiden, im Prototyp Strg+V | zusätzlich `application/x-kde-cutselection` = "1" | offen |
| 15 | Reiter "100 000 Zeilen und Schriften": schnell scrollen | flüssig; notieren, welche Schriften als Kästchen erscheinen | offen |
| 16 | Prototyp läuft, `./run.sh` ein zweites Mal aus Konsole starten | Fenster kommt nach vorn oder blinkt in der Leiste | ok, Fenster blinkt in der Leiste |

Nach Test 6/12 können Testdateien verschoben sein. Ein Neustart legt sie neu an.

## Befunde ohne Handtest

- Die eigene Wayland-Anbindung läuft neben winit auf derselben Verbindung: Start, Zwischenablage sehen, Beenden ohne Fehler.
- Eine zweite Instanz erreicht die erste. Aus der Konsole gibt es kein `XDG_ACTIVATION_TOKEN`; ob KWin das Fenster dann nach vorn holt, zeigt Test 16.
- **winit 0.31 (beta)** bringt Ziehen in beide Richtungen und eine Datei-Zwischenablage mit. eframe 0.38 (neueste Version) nutzt noch winit 0.30. Eine eigene Anbindung ist damit voraussichtlich eine Übergangslösung und sollte hinter einer eigenen Schnittstelle liegen.
- Das Wayland-Protokoll kennt beim Ziehen zwischen Programmen nur Kopieren, Verschieben und Nachfragen. "Verknüpfen" (Alt) geht nur beim Ziehen innerhalb von Tablion.
- X11 ist kein Ziel.
