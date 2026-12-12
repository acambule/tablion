# Icon packs of the kit

One folder is one pack. `../mapping.jsonc` says which icon of which pack stands for which function (`"trash": "codicons:trash"`).

- `codicons/`: selection from [Codicons](https://github.com/microsoft/vscode-codicons) by Microsoft. Icons: Creative Commons Attribution 4.0 (see `codicons/LICENSE`), code: MIT (see `codicons/LICENSE-CODE`).
- `kit/`: own simple drawings, where Codicons has none that fits.

Take an icon from Codicons where there is a fitting one; an own drawing only otherwise, in the style of the pack (16 by 16, the same thin line, rounded corners). A new file is listed in `../src/bundled.rs`.
