# Fonts that SimpleSim ships

Both are compiled into the program (`src/fonts.rs`). The window library's own default fonts
are switched off, because they include the Ubuntu Font Licence (not GPL-compatible).

| File | Use | Version | Licence | Source |
|---|---|---|---|---|
| `Roboto-Regular.ttf` | all normal text | 2.138 (font name table: "Version 2.138", "Licensed under the Apache License, Version 2.0") | Apache-2.0 (`Roboto-LICENSE-Apache-2.0.txt`, byte-identical to `LICENSE` in the release and in the repository) | https://github.com/googlefonts/roboto/releases/download/v2.138/roboto-unhinted.zip, licence https://raw.githubusercontent.com/googlefonts/roboto/main/LICENSE |
| `Hack-Regular.ttf` | numbers and code (monospace) | 3.003 (byte-identical to the file in egui's `epaint_default_fonts` 0.38.1) | MIT, with Bitstream Vera and public-domain DejaVu parts (`Hack-LICENSE.md`) | https://github.com/source-foundry/Hack/releases/download/v3.003/Hack-v3.003-ttf.zip, licence https://raw.githubusercontent.com/source-foundry/Hack/master/LICENSE.md |
