# Changes

One section per version, the newest first. Tablion shows this file under "About → Changelog"; the German text is in `CHANGELOG.md`.

## 1.0.2 – 2026-12-14

- Copy and paste in the file list and in text fields (path bar, renaming, search) also with Ctrl+Insert and Shift+Insert.

## 1.0.1 – 2026-12-13

- Icons of tab groups and in the sidebar can be given a color.
- The settings window can be resized at its lower right corner; the size is remembered.

## 1.0.0 – 2026-12-12

Tablion has been rewritten in Rust. The main points:

### Viewing and finding files

- Details view (with a folding tree), icon and compact view, zoom from 50 to 300 %.
- Path bar with breadcrumbs and text entry, search by name through a folder tree.
- Large and slow folders do not block the window; changes show up by themselves.

### Tabs, groups, split views

- Pin tabs and move them between groups, split the window into up to four panes.
- The session is saved continuously and comes back even after a crash.

### File operations

- Copy, move, delete and rename in the background with progress, pause, cancel and a question on conflicts.
- The trash as a place of its own, with restore.
- Rename several files at once, with a preview.
- Pack and unpack archives with Ark.

### Working with the system

- Clipboard and drag and drop from and to other programs on Wayland.
- "Open with", properties, default file manager.
- The RPM replaces the package of the Python version (`tablion-file-manager`).
- Mount, unmount and eject drives.

### Interface

- Sidebar with places, favorites, remote folders and drives; entries can be shown and hidden, renamed with F2 and given icons of their own.
- The group "Remote" takes folders of synchronised sources (such as OneDrive or Dropbox).
- Rebuilt settings, adjustable context menus, the system font from KDE.
- Icon packs: choose, download, and assign single icons.
- German and English.
- Takes over the session, sidebar and settings of the previous version; the folders of the group "Cloud" go to "Remote".
