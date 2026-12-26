{% raw %}
# Building TrainingRooms

2026-11-02, the lead. The recipe is the one the playbook's plugins use on the Yoga (gsp-visualizer,
elite-rematch, ssbu-quiet-elite-switch, ssbu-tile-cursor: each pins `rust-toolchain.toml` to `1.98.1`, has no
`.cargo/config.toml`, and documented the plain Skyline release command).

## Two toolchains, by design

| Build | Toolchain |
| --- | --- |
| Host tests, Clippy and no-default-features | Rust 1.98.1 from `rust-toolchain.toml` |
| Switch release and diagnostic | `skyline-v3`, selected by cargo-skyline |

- **Host gates:** `cargo test`, `cargo clippy --all-targets -- -D warnings`, `cargo build --no-default-features`.
- **Focused integration tests** use `cargo test --test all -- module_name::`.
  - To select a single test, pass its full name and `--exact`, for example `cargo test --test all -- capabilities::print_cross_needs --exact --ignored`.
  - Register new integration modules in `tests/all/main.rs`.
  - The `native_ui` target supplies the Skyline UI shim and uses the system allocator so the direct hook heap-meter test can measure exact byte deltas.
  - The `parry_start_fresh_set` target substitutes the practice runtime's engine and diagnostic services at the crate root.
- **Vendored crates' own tests:** the root package has no workspace, so the root test gate does not run
  `crates/*/tests`. To check these separately, run `cargo test --manifest-path crates/smash-match-data/Cargo.toml`
  (its tests use the test-only oracle crate `crates/smash-match-data/tests/oracle`) and
  `cargo test --manifest-path crates/hos-lock/Cargo.toml`; same target dir, `CARGO_INCREMENTAL=0`.
- **Size gate:** `python3 -I tools/size_gate.py` reports implementation lines per module and checks the rustfmt-sloc4 ceilings in `size-budget.toml`. Raw sloc4 entries remain as history. The counter excludes blanks, comments, tests, simulator code, diagnostic-only code and `third_party/`.
  - The default remote gate includes a separate `size` step. A test-only run executes the counter's and the gate's host tests (`tests/size_budget.rs`, which needs `/usr/bin/python3` (`python` on Windows) 3.11+ and has no skip switch).
  - The ceiling falls unless the lead approves a recorded increase; see [the size plan](BUDGETS.md#size-plan).
- **Probe check** (rc.10 S4): `cargo check --features named-input-trace` for the Switch target, a gate of every slice
  since that probe was found not to compile. It is the `named-input-trace` row of `tools/feature_matrix.py`'s core set
  (`python3 -I tools/feature_matrix.py --run --mode switch --set core …`), or directly
  `rustup run skyline-v3 cargo check -Zjson-target-spec -Zbuild-std=core,alloc,std,panic_abort --target
  <aarch64-skyline-switch.json> --features named-input-trace` with `RUSTFLAGS=--cfg skyline_std_v3`.
- **Switch builds** (the release and diagnostic commands below) do not use
  the pin. cargo-skyline 3.5.0 runs `rustup run skyline-v3 cargo build -Zbuild-std=core,alloc,std,panic_abort` with
  `RUSTFLAGS=--cfg skyline_std_v3` (strings of the binary, identical on both hosts). The `skyline-v3` toolchain is
  rustc 1.95.0-nightly `a423f68a0` (2026-02-13) with the skyline std: on the Yoga
  `~/.rustup/toolchains/skyline-v3` → `~/.cargo/skyline/toolchain/skyline`; on the Surface in the campaign home
  `/home/intpa/smash-training-lobby/toolchain/tools/rustup/toolchains/skyline-v3`.

The build host’s rustup home must contain `skyline-v3`. No `RUSTUP_TOOLCHAIN` override is needed.
On 2026-11-02 the Surface’s default rustup home lacked that toolchain, and the first build failed with
"the option `Z` is only accepted on the nightly compiler".

**Release std (since v0.5.12):** releases are built with the `tools-condvar32-v2` toolchain, the same `skyline-v3`
with its Switch std patched so `Condvar` reserves the SDK's 32-byte `pthread_cond_t` (`sys/pal/switch/sync/condvar.rs`
sha256 `88c391a41209085153d4397276a5ea3d486ee107c34d9a06fcd7669f9e1374e5`, `sys/pal/switch/time.rs` sha256
`267b4e066f2571452a3bd98097ee454460596e2122845a0d00e8fb2f42910a76`). The stock std reserved 8 bytes, so every thread
handle or condition variable it created overran the heap by 24 bytes. Select it with `RUSTUP_HOME` set to
`/home/intpa/smash-training-lobby/toolchain/tools-condvar32-v2/rustup` (remote-gate `-RustupHome`); `rust-toolchain.toml`
is unchanged.

## Commands

| Output on the build host | Command |
| --- | --- |
| Shipped plugin | `./tools/build_switch.ps1 -TargetDir <directory>` |
| Diagnostics | `./tools/build_switch.ps1 -TargetDir <directory> -Diagnostic` |

For campaign builds, run `remote-gate.ps1 -BuildHost auto` from the Surface to book a free build host;
do not run Cargo on the Surface. The runner uses the `tr-yoga` alias when it selects the Yoga.

### Source paths in Switch artifacts

Cargo reads `[unstable] trim-paths = true` from `.cargo/config.toml`. On the Skyline nightly, the release profile then
remaps object-file paths, including the standard library. Both Switch commands use this profile. The host gates still
use stable Cargo.

Panic paths keep the file name. Examples are `src/model/frame.rs` for this project, `itoa-1.0.18/src/lib.rs` under
the Cargo registry's relative index directory, and `/rustc/<compiler-commit>/library/core/src/panicking.rs` for Rust.

After the remote gate collects both NROs, check them before using either file:

```text
python3 -I tools/nro_path_check.py <release.nro> <diagnostic.nro>
```

The checker scans the whole file for build-machine paths and requires a readable Rust source path in the NRO's
read-only segment. The host suite tests both checks with small fixtures.

### Match release and diagnostic builds across hosts

Use the commands above from a clean checkout with PowerShell 7 and the pinned Skyline toolchain. The launcher
builds its rustc wrapper, then runs Cargo Skyline with the wrapper enabled. It prints the NRO at
`<directory>/aarch64-skyline-switch/release/libtraining_rooms.nro`. The directory defaults to `target` in the checkout.
Build runners must use this launcher for both Switch steps. A raw Cargo Skyline release or diagnostic build
fails with the launcher command. Host tests, Clippy and the no-default-features build use ordinary Cargo.

The wrapper computes the target crate metadata from the crate name, package version, target name, crate type,
edition, enabled configurations and Cargo-remapped crate root. It replaces only the `-C metadata` value.
On Windows it makes a dependency-only pass, replacing only the `--emit` value for that pass. The final compile
adds a response file that maps each native source name to its readable forward-slash spelling.
It reads both `--edition=2021` and `--edition 2021` as the same edition. The wrapper retains every other argument. Host crates and compiler queries use Cargo's original command lines.

There is no per-crate data to regenerate. After a dependency or toolchain update, rerun the release comparison
across Linux and Windows. The wrapper tests cover identical metadata when machine paths differ and exact argument
preservation. The wrapper's source hash gives each revision its own Cargo intermediate cache.

## Evidence

| Surface build, 2026-11-02 | Result |
| --- | --- |
| Source | Clean detached `e8dbcc9`, unchanged pin, no `RUSTUP_TOOLCHAIN` override |
| Script | `/tmp/tr-pin-probe.ps1`: release finished in 16.54 s |
| `libtraining_rooms.nro` SHA-256 | `26a5fef0383d2252f44868257bd7e95ccf17c7157b4e1c00a314e377016303f9` |

- The NRO was byte-identical to the release NRO built earlier with a `RUSTUP_TOOLCHAIN=nightly-2026-02-14` override (`IMPLEMENTATION-PROGRESS.md`) (removed after v0.2.0-rc.1; see that tag), so the build is reproducible and the override is not needed.
- Resident size: `nro_size.py` → 172,032 B.

## Layout archive recipe (package 5, host tool)

| Recipe generation, 2026-11-02 | Artifact |
| --- | --- |
| Private input | Player's stock `info_training` layout archive: 451,604 B on 13.0.5 |
| Committed output | `assets/info_training.tra1`: copy ranges and the plugin's own bytes |

- The **diag** build dumps the archive into `sd:/ultimate/TrainingRooms/stock/`; copy it under the gitignored `eden/runs/<label>/` or a scratch folder and keep the game data private.
- `tools/layout-builder` adds the plugin panes from the runtime's shared table (`src/model/ui/panes.rs`) to `info_training.bflyt`.
- After decompression, `model::archive_recipe` checks the archive length and FNV-1a fingerprint before applying the recipe.

    cd tools/layout-builder && cargo rustc --locked --release --bin layout-builder -- --cfg test   # own CARGO_TARGET_DIR
    layout-builder build <stock info_training.arc> <out dir>                  # target.arc (private), info_training.tra1, report.json
    cp <out dir>/info_training.tra1 assets/info_training.tra1

The waiting-room host uses the same pane table and builder:

    layout-builder build-waiting <stock info_waiting.arc> <out dir>
    cp <out dir>/info_waiting.tra1 assets/info_waiting.tra1
    cp <out dir>/panes-recipe.sha256 assets/panes-recipe.sha256              # the same digest from either build

- **The recipes follow the pane table (guard, 2026-11-04).** Each build also writes `panes-recipe.sha256` (and `pane_table_sha256` in `report.json`): the SHA-256 of `tools/layout-builder/src/pane_table.rs`'s `BUILDER` line (the builder version and the pinned nx-layout-toolbox revision) and every `panes::specs()` entry.
- The committed copy `assets/panes-recipe.sha256` is checked by `tests/pane_recipe_guard.rs`: any change to the pane table without a rebuild of both recipes fails `cargo test`; use the builder commands above.
- 2026-11-04 the badge port changed the pane table without a rebuild, and the candidate's menu never opened (`menu_panes=665 missing=354`).
- Bump `BUILDER` with any builder change that alters the recipes for the same table.

`--cfg test`, on the builder crate only: since rc.10 S3 the plugin files the builder includes by path keep
`panes::specs()` and `archive_recipe::{make, build}` behind `#[cfg(test)]`, so a plain `cargo build` of the builder no
longer compiles. The flag reaches no dependency; 2026-11-13 the builder reproduced the committed `f96bdcfc…` and
`f988800a…` byte for byte from the rc.13 (a′) tree (`30ddd8f5`).

Current recipes (rebuilt 2026-11-24: 12 text boxes of the strip and the combo card hold 40 UTF-16 units, by their
line's capacity (`panes::iv::units`, `panes::cb::units`): the strip's three readout lines, 24 and 32 before, and the
card's reason, link titles and marks, 24 before. No pane added, 1646 as before; layout-builder 0.1.4; the stocks are
unchanged.)

Earlier recipes (rebuilt for rc.15's spacing-grader tag panes; layout-builder 0.1.4; the stocks are unchanged.)

Earlier recipes (rebuilt 2026-11-13 for rc.13's DI chips, E1 x1: three more needle blocks of `CHIPS`, 33 panes, so each
chip carries `P_CmnVector`'s four layers; every layer pane but Neutral's square binds the builder's `tr_chip_add`
material, the rect template's with the stock cursor highlights' additive blend (Add, source alpha, one). layout-builder 0.1.3; the
stocks are unchanged.)

- On 2026-11-08, layout-builder 0.1.2 generated both rc.6 recipes from the merged `panes::specs()` and unchanged stocks.
- The rc.6 sequence bar added 35 panes (`p23/rc6-seq-drill`).
- The r8 recording pop-up (`p23/rc6-cov-rec`) added 28 panes for 12 sublines and the CONNECTIONS column.
- Its CONNECTIONS boxes, pills and tree and the L/R role tabs added 50 panes.
- The section headers' squares, order badges and boxed page tabs added 26 panes.
- The notice plates moved before the notice texts (`p23/rc6-cov-rest`).

| File | SHA-256 | Bytes | Stock archive it applies to |
| --- | --- | ---: | --- |
| `assets/info_training.tra1` | `0ec1af27823b1f417ab33a9b8ccb7cb5a8e07b6b7071a462198855170e5e40f0` (2026-11-24; before: e7667f26's `98de7548…dc54`, 427,195 B) | 427,186 | `info_training.arc` 451,604 B, SHA-256 `90a8dc81751efa9d4521f836be9ccf8a134cb24af9fb5b195211e58203f9317c`, FNV-1a `8833748e9518a461` (`runtime/ui/probe.rs:91`); target 1,004,436 B, fnv `3783d3bffb0e8526` |
| `assets/info_waiting.tra1` | `c61a72d0602c42d8162de1eaac8a670444c6634093a3d65642f73ab3cba15095` (2026-11-24; before: e7667f26's `96f687e3…2006`, 431,175 B) | 431,166 | `info_waiting.arc` 1,284,116 B, SHA-256 `7dcc45360bd84dadffcfe8b47771f5d6b40e44468c6a54cbd3dbb6b4142eea64`, fnv `f3d2cb3ec6a9f0de`; target 1,836,932 B, fnv `c6219abc69094c54` |
| `assets/panes-recipe.sha256` | `12adbc8d5be93d6987fd7159e4ba88eb56955d553429b18455d99e2138afd8c0` (the digest, 2026-11-24; file SHA-256 `3dfa4c1602b2551f4e9ce0797299e9d63adcc7a329c07d70f5860800b6cf4d82`) | 65 | |

Both recipes are embedded in every NRO (`runtime/ui/archive.rs`), so their size is resident size too (the 354 roster
mark panes added about 33 KB to each).

- Its menu, notification and frame-strip roots live beneath `TrModPort` (the frame strip replaced the input log in rc.3).
- The runtime recognizes each archive by its directory member and applies that layout's recipe.
- The two boot buffers each fit the larger recipe's stock/output size; both layouts share the pool and retain the five-second hand-out grace.
- A vanilla fallback uses the second buffer as scratch, so reload timing remains an Eden acceptance gate.

- Historical (superseded by the table above): the waiting recipe candidate generated with builder `44177d8`: stock 1,284,116 B, SHA256 `7dcc45360bd84dadffcfe8b47771f5d6b40e44468c6a54cbd3dbb6b4142eea64`; recipe 65,784 B, SHA256 `599c7d6fe61568efae283356e237eac05784f817c8b2c02db12682b873a35261`; output 1,378,180 B.
- All 183 non-layout archive members and all 63 original pane records remain byte-identical.
- The builder adds 549 panes including the host.
- Raw generation and independent payload/hierarchy checks are retained privately under `eden/runs/ui-waiting-build-44177d8/`; this is build evidence, not runtime acceptance.
- Never commit `target.arc` or the stock archive.

The tool uses the operator's own MIT crate **nx-layout-toolbox** as a git dependency, host only (it is not linked into the plugin):

- origin `https://github.com/crashbandicode/Toolbox-Cli` (crate `nx-layout-toolbox` 0.1.0, MIT, `LICENSE` in the repository); no Forgejo mirror exists (`git.syntaxbyexample.com/intpa/Toolbox-Cli` is not found)
- pinned revision `9010ca890b6339346758fa68bb53075d24aa0f95` (2026-06-01, "Document MeshCodec mesh-framing RE"), in `tools/layout-builder/Cargo.toml` and `Cargo.lock`; the Yoga copy `/home/intpa/toolbox-cli-aux/Toolbox-Cli` used for the first builds is this revision (identical `src/` apart from CRLF line endings)
- reproducible from a clean checkout: 2026-11-02 the recipe built from the git dependency is byte-identical to the committed `assets/info_training.tra1` (sha256 `a1f3ee13...`, target archive fnv `e8a5a9ce3f4ec968`; rebuilt 2026-11-02 after the chip-grid geometry change, in the Ally WSL with `eden/ally/ally-build.sh recipe`: sha256 `225fdfd0...`, target archive fnv `6ba2f66617e6c4ea`, 529,300 B) given the same stock archive.

- Item pictures: the builder reads the 39 PNGs from assets/item-icons (the 38 approved renders and rc.13's Wario bike, an Eden capture cut out by background subtraction), appends BC7 sRGB textures and corresponding picture materials to the stock combined BNTX, and emits the same TRA1 delta format.
- Verify source/destination provenance with `python3 -I tools/carry_ui_items.py`; see the [UI item asset ledger](../tools/provenance-data/ui-item-assets-ledger.txt).
- Regenerate both recipes whenever the shared pane table changes.
- The generated target archives stay private.

## Docs checks

| Host gate | Coverage |
| --- | --- |
| `cargo test` | `tests/docs_gates.rs` runs `python3 -I tools/docs_check.py` on `README.md` and `docs/**/*.md`. |
| Seeded breaks | `tools/test_docs_check.py` and `tools/test_check_external_links.py` verify that the rules detect their failures. |

- It needs `/usr/bin/python3` (`python` on Windows) and has no skip switch, like the size gate.
- It uses no network and no clock.
- In a checkout it asks git for the tracked files and for the clips' blob ids; in a plain export it reads the files themselves.
- [The checker](../tools/docs_check.py) lists every rule, including video blob IDs, headings with links, and the menu and guide budgets.
- These checks also apply:

- **Links.** Every relative link and image resolves to a file or folder (with the exact case), and every `#anchor` to a
  heading or explicit anchor (the forge's heading slugs are not GitHub's: `L+R+A Reset` is `#l-r-a-reset`). A path that starts with `/`
  or leaves the repository fails. Links inside code, code blocks and comments are not read.
- **Orphans.** Every page under `docs/` is reached by a chain of links from `README.md` or `docs/README.md`. A link to a
  folder does not count. The checker supports documented exceptions in `ORPHAN_OK`. Its allowlist is empty.
- **Versions.** The README opens with `Stable release: [vX.Y.Z](…/releases/tag/vX.Y.Z)` for the newest release the operator has booted.
  - The documentation index, Getting started and the Status section of Technical notes link to that same stable tag.
  - A sentence with "newest", "latest", "currently", "current release/build/version" or "this release/build/version" that names another release fails. A pre-release claim must say pre-release and match the README's announcement.
  - Pages that describe their own build (decisions, provenance, measurements, the media and feature ledgers) are skipped, by the list `HISTORICAL` with a reason each; a sentence that has to stay is listed in `CLAIM_OK` with its reason.
  - A list entry that matches nothing fails.
  - The version in `Cargo.toml` and the plugin's entry in `Cargo.lock` must match the stable release or a newer version named as a pre-release in the README. The menu footer starts with that crate version (decided 2026-11-15: the footer and the tag agree).
- **Notice texts.** A text in double quotes that has to be a notice, a refusal or a greyed-row reason must be a string literal of the code the release build compiles in `src/` (or `crates/`), so a reworded notice breaks the page that quotes it.
  - Test code (a `tests/` folder, `*_tests.rs`, `#[cfg(test)]`), host-only simulator code and diag-only code do not count (the size gate's rule, `tools/sloc.py`): the player never sees what only they hold.
  - On `guide/troubleshooting.md` every quoted text counts; on any other player page, a quoted text in a sentence that says notice, refus…, message, help line, reason or greyed; in `RESTRICTIONS.md`, the Message column.
  - A text fits a literal when it is part of it, or fits its `{}` holes ("Loading 6/10" fits "Loading {}/{}").
  - A notice built from pieces at run time goes in `NOTICE_OK` with its reason.
  - The check shows the wording exists in shipped code, not that the notice appears in the situation the page describes.

## Release checklist

| Release work | Authority |
| --- | --- |
| Documentation | The steps below |
| Build, tag, Forgejo release and card | The playbook's `docs/CHECKLIST.md` and the operator's order |

1. Put changes, test scope, file details and known limits on the Forgejo and GitHub release pages. Link to Getting started for installation.
2. For a new stable tag, update the direct stable links in the README, documentation index, Getting started and the Status section of Technical notes, along with any other references to the stable release. For an unbooted feature release, add a separate `Pre-release: [vX.Y.Z](…/releases/tag/vX.Y.Z)` on the README's top line.
3. Put the release in the crate version in the release's name commit (`Cargo.toml` and `Cargo.lock`'s `training_rooms` entry, with `build.rs` `BUILD_NAME`, `tests/build_tag.rs` and the frame.rs build-tag test). The stable build uses build name `release`; its footer reads `X.Y.Z · release <commit>`. The `version-cargo` test requires the crate version to match the README's stable or advertised newer pre-release.
4. Check the release and diagnostic NROs with `python3 -I tools/nro_path_check.py <release.nro> <diagnostic.nro>`.
5. Publish the Forgejo release and its GitHub mirror when the operator approves.
6. Run `python3 -I tools/check_external_links.py` from the repository root.
   - It asks the network about every `http(s)` link in `README.md` and `docs/`, and about the forge's release list, prints a report and changes nothing.
   - It exits 1 when a link fails, or when the forge already has a stable release newer than the stable version the README names; fix those by hand.
   - `--strict` also fails a moved link (a redirect); `--skip REGEX` leaves a URL out.
   - It is not part of `cargo test`: it needs the network.

{% endraw %}
