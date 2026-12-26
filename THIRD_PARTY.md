# Third-party software and credits

RAC-RS 3 is licensed under GPL-3.0-or-later (see LICENSE), with one additional permission for the NVIDIA DLSS files (see the end of
the NVIDIA part). It builds on the work listed below.

*Ratchet & Clank* is a trademark of Sony Interactive Entertainment. This project is not affiliated with or endorsed by Sony or
Insomniac Games.

## Contributors

- **DeSynkro** (https://github.com/DeSynkro): code contributed under GPL-3.0-or-later.
- **khalifax10**: suggested the achievements.
- **Ko-fi supporters**: thank you.

## rac1-decomp

Several level-file readers began as Rust ports of the Python extraction tools in rac1-decomp: terrain, ties, shrubs, sky, level, table-of-contents and collision. The rac1-decomp tools are released under this licence (its LICENSE file, quoted in full; `src/libgcc/` refers to that repository):

```
MIT License

Copyright (c) 2026 Kryštof "Lynder063" Malinda

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

The files in `src/libgcc/` that
come from GCC keep their original license (GPL v2 with the libgcc linking
exception), as stated in each file's header.

*Ratchet & Clank* is a trademark of Sony Interactive Entertainment. This
project is not affiliated with or endorsed by Sony or Insomniac Games.
```

## Wrench

The Wrench modding tools and their documentation (the Ratchet & Clank modding community) describe the game's file formats. rac1-decomp's readers follow them, and so do ours.

## PCSX2

The sound (SPU2), graphics (GS/VU) and CPU behaviour in this project was written against the PCSX2 emulator as a hardware-behaviour reference. PCSX2 is licensed under GPL-3.0-or-later; rac-rs uses the same licence.

## Hardware documentation

psx-spx (Martin Korth / nocash) documents the SPU ADPCM and Gaussian interpolation tables. These are properties of the PlayStation hardware.

## Upscalers and frame generation: AMD FidelityFX and NVIDIA

These DLL files sit next to `rac3-play.exe`. Their licence texts are in `licenses/`.

### AMD FidelityFX Super Resolution (FSR)

`amd_fidelityfx_loader_vk.dll`, `amd_fidelityfx_loader_dx12.dll`, `amd_fidelityfx_upscaler_vk.dll` and `amd_fidelityfx_upscaler_dx12.dll` are
the unmodified signed binaries of the AMD FidelityFX SDK v2.4.0 (`Kits/FidelityFX/signedbin`,
https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK). The SDK's `docs/license.md` puts these files under the MIT licence below,
quoted unchanged; the whole file ships as `licenses/AMD_FidelityFX_LICENSE.md`.

```
Copyright (C) Advanced Micro Devices, Inc.

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the “Software”), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED “AS IS”, WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
```

AMD, the AMD Arrow logo, Radeon and FidelityFX are trademarks of Advanced Micro Devices, Inc. rac-rs is not affiliated with, endorsed by
or sponsored by AMD.

### NVIDIA DLSS

Uses NVIDIA DLSS. NVIDIA RTX™ is a trademark of NVIDIA Corporation.

rac-rs uses the NVIDIA DLSS SDK and the NVIDIA NGX SDK (v310.9.16, https://github.com/NVIDIA/DLSS):

- `nvngx_dlss.dll` is the NVIDIA DLSS Super Resolution runtime, redistributed unmodified.
- `rac_ngx.dll` is this project's small bridge library between the game and that runtime. It contains NVIDIA's NGX SDK library
  (`nvsdk_ngx_d.lib`) in object code form, so it is distributed as a binary only.

These two files are not covered by the GPL. They are licensed to you under the NVIDIA RTX SDKs licence, whose full text ships as
`licenses/NVIDIA_DLSS_SDK_LICENSE.txt` (also at https://github.com/NVIDIA/DLSS/blob/main/LICENSE.txt). Its terms apply to them:
among others, they may not be reverse engineered, decompiled, disassembled or modified, may not be distributed on their own, and are
licensed for use with NVIDIA graphics cards only. DLSS needs an NVIDIA RTX graphics card.

### Frame generation

- `amd_fidelityfx_framegeneration_vk.dll` and `amd_fidelityfx_framegeneration_dx12.dll` are the unmodified signed binaries of the AMD
  FidelityFX SDK v2.4.0 frame generation (`Kits/FidelityFX/signedbin`), under the same MIT licence as the FSR files above
  (`licenses/AMD_FidelityFX_LICENSE.md`).
- `nvngx_dlssg.dll` is the NVIDIA DLSS Frame Generation runtime, redistributed unmodified. Like `nvngx_dlss.dll` it is not covered by
  the GPL: it is licensed to you under the NVIDIA RTX SDKs licence (`licenses/NVIDIA_DLSS_SDK_LICENSE.txt`), with the same terms.
- `sl.interposer.dll`, `sl.common.dll`, `sl.dlss_g.dll`, `sl.reflex.dll` and `sl.pcl.dll` are the unmodified production binaries of
  NVIDIA Streamline SDK v2.14.16 (https://github.com/NVIDIA-RTX/Streamline), under the MIT licence; its licence file ships as
  `licenses/NVIDIA_Streamline_LICENSE.txt` (Copyright (c) 2023 NVIDIA CORPORATION).

NVIDIA, the NVIDIA logo, GeForce, RTX and DLSS are trademarks and/or registered trademarks of NVIDIA Corporation in the U.S. and other
countries. rac-rs is not affiliated with, endorsed by or sponsored by NVIDIA.

### Additional permission under GNU GPL version 3 section 7

If you modify rac-rs, or any covered work, by linking or combining it with the NVIDIA DLSS runtime (`nvngx_dlss.dll`), the NVIDIA DLSS
Frame Generation runtime (`nvngx_dlssg.dll`) or the bridge library `rac_ngx.dll` (or a modified version of those libraries), containing parts covered by the terms of the NVIDIA RTX SDKs licence,
the licensors of rac-rs grant you additional permission to convey the resulting work. This permission covers only those three libraries:
they are not part of the Corresponding Source of rac-rs, and everything else in rac-rs stays under GPL-3.0-or-later.

## Fonts: Barlow

The modern menus use Barlow (Regular, Medium, SemiBold) and Barlow Condensed SemiBold, built into the game.
Copyright 2017 The Barlow Project Authors (https://github.com/jpt/barlow). SIL Open Font License 1.1; the text is in
`licenses/Barlow-OFL.txt`.

## Sound effects

Upgrade cues use recordings by Bart from [68 Workshop Sounds](https://opengameart.org/content/68-workshop-sounds), released under CC0.

## Asset packs

The levels, textures and models in the packs are not under the GPL. They are made for use with this port only. Rights to the original
designs stay with their owners.

## The launcher

The RAC-RS Launcher is a separate download with its own list (`THIRD_PARTY.md` in its repository).

## Rust libraries in the game

The game (`rac3-play.exe`) and the level tool (`tools/levels.exe`) are built with 90 Rust libraries from crates.io.
Each one with its version, licence and origin is listed in `licenses/crates/crates.tsv`; their licence texts are in
`licenses/crates/CRATES.txt`. Three of them ship no text of their own: dasp_sample 0.11.0 and profiling 1.0.18 are used under
Apache-2.0, and spirv 0.4.0 is Apache-2.0. wgpu-hal 30.0.1 (MIT OR Apache-2.0) is a changed copy; the changes are described in the
source in `vendor/wgpu-hal/README_RAC_RS.txt`. The level tool contains Zstandard 1.6.0
(Copyright Meta Platforms, Inc. and affiliates, BSD-3-Clause) through the library zstd-sys.

## Compiler and linker on your PC

Setup makes the game from your disc with these programs. They are unchanged copies, packed in `tools/compiler.tar.xz`.

| Program | Version | Licence | Text |
|---|---|---|---|
| Rust compiler `rustc`, with LLVM 23.1.1 | 1.99.0 | MIT or Apache-2.0; LLVM: Apache-2.0 with LLVM exception | `licenses/rust/` |
| Rust standard library | 1.99.0 | MIT or Apache-2.0 | `licenses/rust/COPYRIGHT-library.html` |
| Linker LLD | 23.1.1 | Apache-2.0 with LLVM exception | `licenses/rust/licenses/` |
| GCC runtime `libgcc_s_seh-1.dll` | as in the Rust package | GPL-3.0 with the GCC Runtime Library Exception | `licenses/rust/COPYING3`, `COPYING.RUNTIME` |
| winpthreads `libwinpthread-1.dll` | as in the Rust package | MIT and BSD | `licenses/mingw-w64/COPYING` |
| mingw-w64 start files and libraries, LLVM libunwind | as in the Rust package | see the texts; libunwind: Apache-2.0 with LLVM exception | `licenses/mingw-w64/` |

The source of the GCC runtime is at https://gcc.gnu.org/git/gcc.git, the source of winpthreads and mingw-w64 at
https://github.com/mingw-w64/mingw-w64. Parts of the Rust standard library, mingw-w64 and libunwind are also linked into the game.

## Python

`tools/python` is the unchanged embeddable package of Python 3.14.8 from python.org. `licenses/PYTHON-LICENSE.txt` holds the
licence of Python and of bzip2, libffi, Zstandard and Microsoft's C runtime files. The other parts inside it:

| Part | Version | Licence | Text |
|---|---|---|---|
| OpenSSL | 3.5.9 | Apache-2.0 | `licenses/python/OpenSSL-LICENSE.txt` |
| mpdecimal | 4.0.0 | BSD-2-Clause | `licenses/python/mpdecimal-COPYRIGHT.txt` |
| XZ Utils (liblzma) | 5.2.5 | public domain | `licenses/python/xz-COPYING.txt` |
| zlib-ng | 2.2.4 | zlib | `licenses/python/zlib-ng-LICENSE.md` |
| SQLite | 3.50.4 | public domain | `licenses/python/SQLite-notice.txt` |
| LibTomMath | | public domain | `licenses/python/libtommath-LICENSE.txt` |
| expat and smaller parts | | MIT and others | `licenses/python/PYTHON-INCORPORATED-SOFTWARE.rst` |

## Microsoft C++ runtime

DLSS, FSR and frame generation need Microsoft's Visual C++ runtime. It is not part of the download: the launcher offers to get
Microsoft's own installer.

## Arsenal Mastery and the mod loader

Arsenal Mastery (`mods/arsenal-mastery-2016`) is part of this project, under the MIT licence in its folder. It is switched off until you
switch it on. Its pages use the font Chakra Petch (SIL Open Font License 1.1, text in `mods/arsenal-mastery-2016/fonts/OFL.txt`).

`omniloader.dll` is OmniLoader 0.2.4, Copyright (c) AsobiCodes, MIT or Apache-2.0. It contains the script language Luau (MIT, Roblox
Corporation, and Lua, MIT, Lua.org, PUC-Rio) and 20 Rust libraries, and follows the OpenRAC SDK 1.3 (MIT). All texts are in
`licenses/omniloader/`. mlua-sys ships no text of its own; it belongs to mlua and has the same MIT licence.
