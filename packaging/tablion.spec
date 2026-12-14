# Tablion: file manager for Linux (Wayland). Built from a source archive that carries the
# vendored Rust crates, so the build needs no network (see build-rpm.sh).

# The licenses of everything inside: Tablion itself (EUPL-1.2), the Rust libraries (see the
# allowed list in src/deny.toml), the fonts of egui, the icons (Codicons, CC-BY-4.0).
%global debug_package %{nil}

Name:           tablion
Version:        %{?tablion_version}%{!?tablion_version:1.0.2}
Release:        1%{?dist}
Summary:        File manager with tabs, groups and split views
License:        EUPL-1.2 AND MIT AND Apache-2.0 AND BSD-2-Clause AND BSD-3-Clause AND ISC AND Zlib AND Unicode-3.0 AND 0BSD AND Unlicense AND OFL-1.1 AND Ubuntu-font-1.0 AND CC-BY-4.0
URL:            https://github.com/acambule/tablion
Source0:        %{name}-%{version}.tar.gz

ExclusiveArch:  x86_64
BuildRequires:  cargo
BuildRequires:  gcc

# The package of the Python version ships the same desktop file; this one replaces it.
Obsoletes:      tablion-file-manager < 1.0.0

# The window and graphics libraries are loaded when the program starts, not linked.
Requires:       libwayland-client
Requires:       libwayland-egl
Requires:       libxkbcommon
Requires:       libglvnd-egl
# Archives and file dialogs are left to other programs (the settings say which).
Recommends:     ark
Recommends:     kdialog
# For downloading and adding icon packs.
Recommends:     curl
Recommends:     unzip
Suggests:       zenity

%description
Tablion is a file manager for Linux (KDE and other Wayland desktops). It shows folders in
tabs, groups the tabs, splits the window into up to four panes and does file operations in the
background with a queue, pause and undo-friendly conflict handling. Packing and unpacking
archives and choosing files are left to programs such as Ark and KDialog.

%prep
%autosetup -n %{name}-%{version}

%build
cd src
# The project asks for a fast linker that a build machine may not have.
export CARGO_TARGET_DIR="$PWD/dist"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=gcc
export RUSTFLAGS="-C debuginfo=0"
cargo build --release --locked --offline -p app \
    --config 'source.crates-io.replace-with="vendored-sources"' \
    --config 'source.vendored-sources.directory="vendor"'

%install
install -D -m 0755 src/dist/release/tablion %{buildroot}%{_bindir}/tablion
install -D -m 0644 packaging/tablion.desktop %{buildroot}%{_datadir}/applications/tablion.desktop

%files
%license LICENSE
%license packaging/THIRD-PARTY-LICENSES.txt
%doc README.md CHANGELOG.md CHANGELOG.en.md
%{_bindir}/tablion
%{_datadir}/applications/tablion.desktop

%changelog
* Mon Dec 14 2026 Antonio Cambule <dev@cambule.info> - 1.0.2-1
- Ctrl+Insert and Shift+Insert copy and paste in the file list and in text fields.

* Sun Dec 13 2026 Antonio Cambule <dev@cambule.info> - 1.0.1-1
- Icon colors, resizable settings window.

* Sat Dec 12 2026 Antonio Cambule <dev@cambule.info> - 1.0.0-1
- Release version.

* Fri Dec 11 2026 Antonio Cambule <dev@cambule.info> - 0.1.0-1
- First package of the Rust version
