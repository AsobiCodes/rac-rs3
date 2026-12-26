# Third-party material

OmniLoader's code is written from the public, MIT-licensed OpenRAC SDK documentation and data. No
code of OpenRAC's GPL-3.0 port, of ReRAC or of any other port was read or copied.

## OpenRAC SDK 1.3 (MIT)

Source: the OpenRAC SDK release 1.3.0 (docs, `bindings/rac1.json`, `types/rac1.d.luau`,
`include/openrac/keys.h`, `tools/package_mod.py`, `template-script`). Used for:

- the manifest format and every rule of the package checker (`src/manifest.rs`, `settings.rs`);
- the `openrac` Luau API, the sandbox rules, the time budget and failure handling (the budget
  differs on purpose: ours is 2 ms per tick on average, hard stop at 50 ms, instead of OpenRAC's
  2 ms per call)
  (`src/api.rs`, `api_hooks.rs`, `sandbox.rs`, `chain.rs`);
- the shape of the binding JSON (`src/binding.rs`) and of `status.json` / `plugins.json`;
- the key, mouse button and wheel names (`src/keys_table.rs`, names only);
- test fixtures: `tests/fixtures/rac1-binding.json` and `tests/fixtures/template-script/`.

The SDK licence is in `tests/fixtures/OPENRAC_SDK_LICENSE` and the template's own licence in
`tests/fixtures/template-script/LICENSE`.

## Linked libraries

- Luau (MIT), through `mlua` (MIT) and `luau0-src` / `mlua-sys` (MIT): the script engine, compiled into
  the library.
- `serde_json` and `serde` (MIT OR Apache-2.0).
- `libloading` (ISC), tests only.

## Not included

The GPL-3.0 `button-swap` mod of `OpenRAC/rac1-mods` is used by one test only when it is found next
to the crate (`../refs/rac1-mods/button-swap`). It is not copied into this repository.

## OpenRAC SDK native-mod interface (MIT)

`include/openrac/openrac_mod.h`, `keys.h`, `games/rac1.h` and `docs/native-c.md` of the OpenRAC SDK 1.3 (MIT) were read and followed exactly: the `openrac_api`, `openrac_input` and `openrac_mod_info` layouts in `src/native/table.rs`, the key usage table in `src/keys_table.rs`, and the hand-written copy in `tests/native_test_mod`. No OpenRAC port code and no GPL mod source is used.

In this crate the format's names are spelled `omni`: the manifest `omni-mod.json`, the Luau global
`omni`, the native exports `omni_mod_*`, the layouts `omni_api` / `omni_input` / `omni_mod_info`
and the variable `OMNI_MOD_DATA_DIR`. The OpenRAC spellings above are still read, so OpenRAC mods
load unchanged.
