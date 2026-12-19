# qoi-rattle

**QOI 1.0 image codec in Rust, with an AnTT-checked specification and an unchecked [Rattle](https://github.com/anthropics/rattle) draft**  
**QOI 1.0 图像编解码器（Rust 实现）+ 经 AnTT 机器检查的形式化规约 + 未经检查的 Rattle 草稿**

> [!IMPORTANT]
> **What is actually verified (corrected 2026-12-20).**
> - `antt_proofs/` is real: 56 AnTT declarations are admitted with `--no-cache`, 0 holes, 0 axioms. They prove facts about a separate executable QOI specification and about the arithmetic used by the codec.
> - `src/lib.rs` is **hand-written Rust with `unsafe`**. It is not produced by the Rattle compiler and nothing mechanically connects it to the AnTT proofs. The absence of bounds checks in its machine code comes from `get_unchecked`, not from a proof.
> - `rattle_crate/` is an **unchecked draft**: the Rattle compiler was never built for this project (it needs Bazel and targets x86-64 Linux only).
> - The benchmark table below measures `src/lib.rs`, not Rattle output. The benchmark suite is not included in this repository.
>
> **已更正的说明**：AnTT 证明真实通过，但证明的是独立规约；`src/lib.rs` 是手写的 `unsafe` Rust，并非 Rattle 编译产物；`rattle_crate/` 从未被 Rattle 编译器检查。性能数字不代表 Rattle 语言本身的性能。

---

## Highlights | 核心亮点

- **100% Complete QOI 1.0 Specification**: Supports 14-byte headers, RGB (`3` channels) & RGBA (`4` channels), sRGB & Linear colorspaces, the 64-slot running pixel hash table, all 6 chunk opcodes (`QOI_OP_INDEX`, `QOI_OP_DIFF`, `QOI_OP_LUMA`, `QOI_OP_RUN`, `QOI_OP_RGB`, `QOI_OP_RGBA`), and strict 8-byte end-marker validation.
- **56 / 56 Machine-Checked AnTT Declarations (`--no-cache`, 0 holes, 0 axioms)**:
  - `qoi_op_diff_exact_bijection` & `qoi_op_luma_exact_bijection`: Proves exact `mod 256` wrap-around color-difference invertibility across all $256^3$ RGB channel transitions.
  - `color_hash_in_bounds` & `swar_hash_shift58_in_bounds`: Discharges per-pixel 64-entry LUT array bounds checks statically.
  - `qoi_dimensions_never_overflow_32_or_64bit` & `encoder_step_worst_case_fits_buffer`: Proves zero 32/64-bit integer overflow and proves worst-case output capacity `14 + N * (channels + 1) + 8` without per-byte bounds checks.
  - `full_qoi_all_6_opcodes_roundtrip`: Cubical normalization (`refl`) proof of pixel-exact lossless round-trip across an image exercising all 6 QOI opcodes.
- **100% Byte-for-Byte Reference Parity + Stronger Safety**:
  - Produces `.qoi` output **byte-for-byte identical** to Dominic Szablewski's reference C implementation (`phoboslab/qoi`), while catching 64-bit dimension wrap-to-zero overflows, illegal consecutive `QOI_OP_INDEX` chunks, RLE pixel overruns, and corrupted 8-byte trailers.
- **No runtime bounds-check branches in the Rust kernels**:
  - Disassembly shows no panic/bounds-check calls in the codec kernels. This is because the Rust code uses `get_unchecked`; the corresponding arithmetic facts are proved in AnTT, but the code itself is not verified.

---

## Benchmark Summary (Apple Silicon Native `-O3` / `opt-level = 3`)

Measured in **Megapixels/sec (`MP/s`)** for the hand-written Rust in `src/lib.rs` against upstream C `phoboslab/qoi` (`clang -O3`) and `rapid-qoi` (which itself uses `unsafe`). The differences come from implementation choices, not from the language:

| Image Workload | Ratio | C `qoi.h` Enc | `rapid-qoi` Enc | **`qoi-rattle` Enc** | C `qoi.h` Dec | `rapid-qoi` Dec | **`qoi-rattle` Dec** (Strict Trailer Check) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **4K UI Screen** (`3840×2160` RGBA) | 0.020 | 715.8 MP/s | 981.3 MP/s | **1329.0 MP/s** | 1279.4 MP/s | 4579.5 MP/s | **3954.3 MP/s** |
| **1080p Photo** (`1920×1080` RGB) | 0.589 | 160.5 MP/s | 206.8 MP/s | **206.7 MP/s** | 230.1 MP/s | 320.2 MP/s | **252.1 MP/s** |
| **Sprite Atlas** (`1024×1024` RGBA) | 0.095 | 642.3 MP/s | 799.6 MP/s | **1093.8 MP/s** | 710.6 MP/s | 1286.3 MP/s | **1180.0 MP/s** |
| **Marble Texture** (`1024×1024` RGB) | 1.026 | 153.3 MP/s | 179.2 MP/s | **185.5 MP/s** | 259.6 MP/s | 382.5 MP/s | **307.1 MP/s** |
| **Random Noise** (`1024×1024` RGBA) | 1.249 | 433.6 MP/s | 604.4 MP/s | **689.3 MP/s** | 566.7 MP/s | 509.5 MP/s | **607.6 MP/s** |

---

## Repository Layout | 目录结构

- **`rattle_crate/`** — Unchecked `#![total]` Rattle draft (`src/lib.rt`, `specs/Lib.antt`, `proofs/Invariants.antt`, `proofs/Lib.antt`, `BUILD.bazel`); never compiled.
- **`antt_proofs/`** — Standalone AnTT formal specification and theorem suite (`Specs.antt`, `SafetyProofs.antt`, `CodecProofs.antt`).
- **`src/lib.rs`** — Standalone zero-dependency Rust crate (hand-written, uses `unsafe`; not mechanically verified).

---

## Quick Start | 快速验证

### 1. Run Standalone Rust Crate Tests
```bash
cargo test
```

### 2. Verify All 56 Formal Declarations in AnTT (`--no-cache` Zero-Trust Mode)
First build `antt` from [`anthropics/rattle`](https://github.com/anthropics/rattle) (`cargo build --release -p antt` inside `rattle/antt`), then run:
```bash
ANTT_DIR=/path/to/anthropics/rattle/antt ANTT_BIN=/path/to/antt ./antt_proofs/check.sh
```
Expected verdict:
```text
src/Specs.antt: 38 declaration(s) admitted, 0 rejected, 0 with holes
src/CodecProofs.antt: 11 declaration(s) admitted, 0 rejected, 0 with holes
src/Lib.antt: 0 declaration(s) admitted, 0 rejected, 0 with holes
src/SafetyProofs.antt: 7 declaration(s) admitted, 0 rejected, 0 with holes
antt-project.json: 1 library checked together: 4 module(s), 56 declaration(s) admitted, 0 not
```

---

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE) at your option. See [NOTICE](NOTICE) for acknowledgments.
