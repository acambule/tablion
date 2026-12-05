# Feature: Laufwerksübersicht

Spezifikation für eine spezielle Laufwerksansicht in Tablion, die als eigener virtueller View innerhalb des bestehenden Pane- und Tab-Systems behandelt wird.

## Zielbild

`Laufwerke` im Navigator wird zu einem aktiv nutzbaren Einstiegspunkt.

Die Ansicht zeigt alle verfügbaren lokalen Laufwerke und relevanten eingehängten Datenträger in einer zentralen Übersicht, ähnlich dem mentalen Modell von `Dieser PC` unter Windows. Sie dient primär der Orientierung und Navigation, nicht der Datenträgerverwaltung.

## Nutzerverhalten

- Linksklick auf `Laufwerke` öffnet die Laufwerksübersicht im aktiven Pane.
- Mittelklick auf `Laufwerke` öffnet dieselbe Laufwerksübersicht in einem neuen Tab.
- Die Laufwerksübersicht ist ein Spezial-View und kein normales Verzeichnis.
- Doppelklick oder Aktivierung eines Laufwerks in der Übersicht öffnet das konkrete Laufwerk beziehungsweise das gemountete Ziel als normalen lokalen Pfad.
- Die Laufwerksübersicht selbst ist nicht editierbar und nicht umbenennbar.
- Drag'n Drop auf die Laufwerksübersicht ist nicht Teil von v1.

## Fachliches Modell

- Einführung eines virtuellen lokalen Spezialorts für die Laufwerksübersicht, getrennt von normalen Pfaden.
- Dieser Spezialort darf nicht als reales Dateisystemverzeichnis behandelt werden.
- Der Spezialort muss in Navigation, Tabs, Fenstertitel und Historie als eigener Kontext erkennbar sein.
- Einzelne Laufwerkskacheln repräsentieren reale lokale Ziele, die aus der bestehenden Navigator-Logik für `system-drives` abgeleitet werden.
- Die Laufwerksübersicht ist lokal fokussiert. Cloud- und Remote-Kontexte gehören nicht zu diesem Spezial-View.

### Kanonische Repräsentation des Spezialorts

- `PaneLocation.kind = "special"`
- `PaneLocation.path = "drives-overview"`
- `PaneLocation.remote_id = None`
- `drives-overview` ist ein stabiler Spezialort-Schlüssel und kein Dateisystempfad.

## UI / UX

- Standardansicht beim Öffnen ist `Icon-Modus`.
- Die Übersicht zeigt Laufwerke als Kacheln in einer gruppierten Spezialansicht.
- Es gibt zwei visuelle Gruppen:
  - `Feste Laufwerke`
  - `Externe Laufwerke`
- Wenn Root `/` vorhanden ist, steht dieser Eintrag innerhalb von `Feste Laufwerke` an erster Stelle.
- Die restliche Sortierung innerhalb der Gruppen ist für v1 nicht relevant.
- Wenn ein Laufwerk nicht eindeutig als extern klassifizierbar ist, wird es in v1 als `Festes Laufwerk` behandelt.
- Jede Kachel zeigt mindestens:
  - Laufwerksname
  - Icon
  - Pfad oder Mount-Punkt
- Optional können, wenn technisch einfach verfügbar, zusätzliche Kurzinfos direkt in der Kachel erscheinen:
  - Gesamtgröße
  - Freier Speicher

### Detailpanel

- Unterhalb der Laufwerksübersicht gibt es ein read-only Detailpanel.
- Das Panel sitzt im bestehenden Pane-Layout unterhalb des `view_stack`.
- Das Panel ist nur im Spezial-View `Laufwerke` sichtbar.
- Das Panel aktualisiert sich anhand der aktuellen Selektion.
- Ohne Selektion zeigt das Panel einen neutralen Leerzustand.
- Das Panel zeigt in v1 immer feste Informations-Slots:
  - Anzeigename
  - Pfad / Mount-Punkt
  - Kategorie
  - Gesamtspeicher
  - Freier Speicher
  - Belegter Speicher
- Wenn Metadaten nicht verfügbar sind, werden neutrale Platzhalter wie `—` angezeigt. Es erscheinen keine Fehlerdialoge allein wegen fehlender Laufwerksdetails.

## Technischer Ansatz

### Architektur

- Die Laufwerksübersicht wird als Spezial-View im bestehenden Pane-System umgesetzt, nicht als normaler Ordner und nicht nur als Navigator-Hilfsdialog.
- Empfohlener Ansatz ist eine Erweiterung des bestehenden `PaneLocation`-Konzepts um einen lokalen Spezialkontext statt der Verwendung eines künstlichen Pseudo-Pfads.
- Normale Dateioperationen, Refresh-Logik und Dateimodelle müssen diesen Spezialort explizit erkennen und gesondert behandeln.
- Der Spezial-View wird als eigenes zusätzliches Widget im bestehenden `view_stack` des `PaneController` umgesetzt.

### Öffnung aus dem Navigator

- `NavigatorManager` behandelt `Drives` beziehungsweise `Laufwerke` als öffnungsfähigen Spezialkontext.
- `MainWindow.on_nav_click()` öffnet bei `Laufwerke` nicht zu einem realen Pfad, sondern in den Spezial-View.
- `MainWindow.on_nav_middle_click()` öffnet denselben Spezial-View in einem neuen Tab.
- Das bestehende Verhalten anderer Navigator-Einträge bleibt unverändert.

### Pane-Integration

- `PaneController.navigate_to()` benötigt einen separaten Behandlungspfad für Spezialorte.
- Für den Spezialort `Laufwerke` darf kein `QFileSystemModel.setRootPath()` aufgerufen werden.
- Stattdessen wird eine dedizierte View-Aufbereitung oder ein dediziertes Modell für die Laufwerkskacheln verwendet.
- Der Spezial-View liegt als zusätzliches Widget im `view_stack`; das Detailpanel bleibt davon getrennt im Pane-Layout darunter.
- Tab-Titel sollen `Laufwerke` anzeigen.
- Der Fenstertitel soll `Laufwerke - Tablion` anzeigen.
- Beim Öffnen dieses Spezialorts wird automatisch `Icon-Modus` aktiviert.
- Die Rückkehr von `Laufwerke` zu normalen lokalen Ordnern darf das Verhalten anderer Tabs und Pane-Zustände nicht regressiv verändern.
- Die Path-Bar zeigt im Spezial-View keinen echten Pfad, sondern den nicht editierbaren Kontext `Laufwerke`.
- Innerhalb des Spezial-Views gibt es keine Breadcrumb-Navigation.
- Beim Öffnen eines Laufwerks wechselt die Path-Bar zurück in das normale lokale Pfadverhalten.
- Der Spezialort `drives-overview` wird normal in `TabState.location`, Tab-Historie und Session-Persistenz gespeichert.
- Wenn ein Tab beim Beenden auf `drives-overview` stand, wird dieser Spezial-View beim nächsten Start wiederhergestellt.
- `Zurück` darf von einem geöffneten Laufwerk wieder auf `Laufwerke` führen, wenn der Nutzer von dort gekommen ist.
- `Eine Ebene nach oben` ist im Spezial-View deaktiviert oder wirkungslos.

### Datenquelle

- V1 verwendet die bestehende Systemlaufwerk-Ermittlung aus `NavigatorManager.get_system_drive_entries()` als Ausgangspunkt.
- Die Kachelliste wird direkt aus dieser Quelle aufgebaut.
- Zusätzliche Metadaten wie Gesamtgröße und freier Platz werden in v1 synchron lokal ergänzt.
- Die Gruppenzuordnung `Feste Laufwerke` versus `Externe Laufwerke` erfolgt in v1 heuristisch.
- Wenn ein Eintrag klar als Wechselmedium oder externes Gerät erkennbar ist, wird er als `Externes Laufwerk` behandelt.
- Alle übrigen oder nicht eindeutig klassifizierbaren Einträge werden konservativ als `Festes Laufwerk` behandelt.
- Die Datenermittlung muss robust gegen folgende Fälle sein:
  - Fehlende Berechtigungen
  - Nicht gemountete oder nur kurzzeitig verfügbare Wechselmedien
  - Laufwerke, die während der Laufzeit erscheinen oder verschwinden
  - Teilweise fehlende Größen- oder Typinformationen
- Wenn Metadaten fehlen oder nicht lesbar sind, bleiben Kachel und Detailpanel stabil und zeigen Platzhalter.
- Eine spätere Erweiterung darf manuelle Korrektur und persistentes Merken der Gruppenzuordnung pro Laufwerk ergänzen, ist aber nicht Teil von v1.

### Detailpanel

- Das Detailpanel gehört ausschließlich zum Spezial-View `Laufwerke`.
- Die Anzeige wird bei Selektionswechsel aktualisiert.
- In normalen Datei-Ansichten bleibt dieses Panel verborgen.
- V1 enthält keine Aktionen im Panel, sondern nur read-only Informationen.

### Interaktionsregeln im Spezial-View

- Einfachklick auf eine Kachel selektiert das Laufwerk und aktualisiert das Detailpanel.
- Doppelklick oder `Enter` auf eine selektierte Kachel öffnet den realen lokalen Pfad.
- Mittelklick auf einzelne Laufwerkskacheln hat in v1 keine Sonderfunktion.
- Der Spezial-View ist in v1 ein read-only Navigations-View.
- Deaktiviert oder ohne Wirkung sind:
  - `Kopieren`
  - `Ausschneiden`
  - `Einfügen`
  - `Umbenennen`
  - `Löschen`
  - `Neue Datei`
  - `Neuer Ordner`
  - Drag'n Drop
  - Inline-Edit
  - Rekursive Suche
- Aktiv bleiben:
  - Selektion
  - Doppelklick / `Enter` zum Öffnen
  - `F5` zum Aktualisieren der Laufwerksübersicht
  - `Zurück` im Rahmen der normalen Tab-Historie
  - Normale Tab- und Pane-Navigation

### Refresh-Verhalten

- `F5` baut die komplette Laufwerksübersicht neu auf.
- Dabei werden sowohl die Liste aus `get_system_drive_entries()` als auch die synchronen Detailmetadaten vollständig neu geladen.
- Es gibt keinen Mischbetrieb mit `QFileSystemModel`-Refresh.
- Wenn ein selektiertes Laufwerk während des Refreshs verschwindet, wird die Selektion verworfen und das Detailpanel geht in den Leerzustand.
- Wenn ein zuvor selektiertes Laufwerk nach dem Refresh noch existiert, darf die Selektion wiederhergestellt werden.

## Akzeptanzkriterien

- Klick auf `Laufwerke` öffnet im aktiven Pane die Laufwerksübersicht.
- Mittelklick auf `Laufwerke` öffnet die Laufwerksübersicht in einem neuen Tab.
- Die Laufwerksübersicht startet im `Icon-Modus`.
- Die Übersicht zeigt alle aktuell erkannten Laufwerke aus derselben Quelle wie der Navigator.
- Die Laufwerksübersicht trennt visuell zwischen `Festen Laufwerken` und `Externen Laufwerken`.
- Root `/` steht, falls vorhanden, zuerst innerhalb von `Feste Laufwerke`.
- Die Aktivierung eines Laufwerks öffnet den zugehörigen realen lokalen Pfad.
- Das untere Panel zeigt read-only Zusatzinformationen zur aktuellen Auswahl.
- Der Spezial-View kann normal in Tabs, Historie und Session-Wiederherstellung vorkommen.
- Normale Verzeichnisnavigation, Drag'n Drop und Dateimodell-Refresh werden durch den Spezialort nicht regressiv beschädigt.
- Wenn Laufwerksmetadaten partiell fehlen, bleibt die Ansicht stabil und nutzbar.

## Umsetzungsplan

### 1. Spezialort modellieren

- Virtuellen `Laufwerke`-Ort im Navigations- und Pane-Modell definieren.
- Festlegen, wie dieser Ort in Tabs, Fenstertitel und Historie repräsentiert wird.

### 2. Navigator-Verhalten anbinden

- Klick und Mittelklick auf `Laufwerke` in `MainWindow` auf den Spezialort verdrahten.
- Bestehendes Verhalten anderer Navigator-Einträge unverändert lassen.

### 3. Spezial-View im Pane einführen

- Im `PaneController` einen separaten Anzeigepfad für Spezialorte ergänzen.
- Für `Laufwerke` initial `Icon-Modus` erzwingen.
- Eigenes Widget im `view_stack` für `drives-overview` einführen.
- Normales `QFileSystemModel` für diesen Ort umgehen.

### 4. Laufwerksdaten darstellen

- Aus der bestehenden Laufwerksermittlung eine View-Datenstruktur für Kacheln aufbauen.
- Gruppierung in `Feste Laufwerke` und `Externe Laufwerke` ergänzen.
- Kachelaktivierung auf reale lokale Ziele verbinden.

### 5. Detailpanel ergänzen

- Unteres read-only Panel im Pane-Layout unterhalb des `view_stack` ergänzen und nur für die Laufwerksübersicht einblenden.
- Selektionsgebundene Metadatenanzeige implementieren.

### 6. Robustheit und Refresh

- Aktualisierung der Laufwerksübersicht definieren, ohne normale Dateibaum-Refresh-Logik mit dem Spezial-View zu vermischen.
- Fehler und fehlende Metadaten defensiv behandeln.

## Testfälle und Szenarien

- Klick auf `Laufwerke` bei leerem, einfachem und gesplittetem Workspace.
- Mittelklick auf `Laufwerke` mit Vordergrund- und Hintergrund-Tab-Verhalten.
- Öffnen eines Laufwerks aus der Übersicht.
- Wechsel zwischen Spezial-View und normalen lokalen Ordnern im selben Tab.
- Split-View mit Spezial-View in einem Pane und normalem Ordner im anderen Pane.
- Verhalten bei fehlender Größeninformation oder nicht lesbarem Mount.
- Verhalten bei Wechselmedien, die während der Laufzeit erscheinen oder verschwinden.
- Sicherstellen, dass Drag'n Drop und lokale Dateioperationen in normalen Ordnern unverändert funktionieren.

## Offene Folgeideen

- Optional später Aktionen im Detailpanel ergänzen, zum Beispiel `Aktualisieren`, `Öffnen`, `Aushängen` oder eine tiefere Eigenschaftenansicht.
- Optional später weitere Laufwerksmetadaten anzeigen, zum Beispiel Dateisystemtyp, Gerätebezeichnung oder UUID, soweit plattformverträglich verfügbar.
- Optional später eine Windows-ähnliche Mischansicht aus Laufwerken, Spezialordnern und Wechselmedien als eigener Startkontext evaluieren.

## Annahmen und festgelegte Defaults

- Dokumentpfad: `documentation/drives-overview.md`
- Feature-Name: `Laufwerksübersicht`
- Kanonischer Spezialort: `PaneLocation(kind="special", path="drives-overview", remote_id=None)`
- Linksklick ersetzt die aktuelle Pane-Ansicht, Mittelklick öffnet einen neuen Tab.
- V1 enthält ein read-only Detailpanel ohne Aktionen.
- V1 ist lokal fokussiert. Cloud- und Remote-Kontexte gehören nicht zu diesem Spezial-View.
- V1 nutzt die bestehende Systemlaufwerk-Erkennung als Basis und erweitert sie nur bei Bedarf um Metadaten.
- Der Spezial-View wird als eigenes Widget im bestehenden `view_stack` umgesetzt.
- Der Spezialort wird normal historisiert und persistiert; `Eine Ebene nach oben` ist dort deaktiviert oder ohne Wirkung.
