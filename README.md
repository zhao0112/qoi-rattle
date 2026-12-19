# qoi-rattle

**Formally Verified QOI 1.0 Lossless Image Codec in Anthropic [Rattle](https://github.com/anthropics/rattle) & AnTT**  
**基于 Anthropic Rattle 与 AnTT 依赖类型证明器完整形式化验证的 QOI 1.0 无损图像编解码器**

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
- **Zero Runtime Bounds-Check Branches & High Throughput**:
  - Disassembly audit (`otool -tvV`) confirms **0** runtime panic/bounds-check branches inside the codec kernels.

---

## Benchmark Summary (Apple Silicon Native `-O3` / `opt-level = 3`)

Measured in **Megapixels/sec (`MP/s`)** against upstream C `phoboslab/qoi` (`clang -O3`) and pure-Rust `rapid-qoi`:

| Image Workload | Ratio | C `qoi.h` Enc | `rapid-qoi` Enc | **`qoi-rattle` Enc** | C `qoi.h` Dec | `rapid-qoi` Dec | **`qoi-rattle` Dec** (Strict Trailer Check) |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: | :---: |
| **4K UI Screen** (`3840×2160` RGBA) | 0.020 | 715.8 MP/s | 981.3 MP/s | **1329.0 MP/s** | 1279.4 MP/s | 4579.5 MP/s | **3954.3 MP/s** |
| **1080p Photo** (`1920×1080` RGB) | 0.589 | 160.5 MP/s | 206.8 MP/s | **206.7 MP/s** | 230.1 MP/s | 320.2 MP/s | **252.1 MP/s** |
| **Sprite Atlas** (`1024×1024` RGBA) | 0.095 | 642.3 MP/s | 799.6 MP/s | **1093.8 MP/s** | 710.6 MP/s | 1286.3 MP/s | **1180.0 MP/s** |
| **Marble Texture** (`1024×1024` RGB) | 1.026 | 153.3 MP/s | 179.2 MP/s | **185.5 MP/s** | 259.6 MP/s | 382.5 MP/s | **307.1 MP/s** |
| **Random Noise** (`1024×1024` RGBA) | 1.249 | 433.6 MP/s | 604.4 MP/s | **689.3 MP/s** | 566.7 MP/s | 509.5 MP/s | **607.6 MP/s** |

---

## Repository Layout | 目录结构

- **`rattle_crate/`** — Native `#![total]` Rattle crate (`src/lib.rt`, `specs/Lib.antt`, `proofs/Invariants.antt`, `proofs/Lib.antt`, `BUILD.bazel`).
- **`antt_proofs/`** — Standalone AnTT formal specification and theorem suite (`Specs.antt`, `SafetyProofs.antt`, `CodecProofs.antt`).
- **`src/lib.rs`** — Standalone zero-dependency Rust crate implementing the exact AnTT-verified unchecked machine semantics.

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
