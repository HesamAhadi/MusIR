<div align="center">

# MusIR

### An LLVM-Style, Zero-Dependency Compiler Ecosystem for Symbolic Music

[![CI](https://github.com/HesamAhadi/MusIR/actions/workflows/ci.yml/badge.svg)](https://github.com/HesamAhadi/MusIR/actions/workflows/ci.yml)
[![Version](https://img.shields.io/badge/release-v1.0.0-brightgreen.svg)](https://github.com/HesamAhadi/MusIR/releases/tag/v1.0.0)
[![Rust](https://img.shields.io/badge/Rust-Zero%20External%20Dependencies-orange.svg)](https://www.rust-lang.org/)
[![C-ABI](https://img.shields.io/badge/FFI-C--ABI%20%2F%20Python%20%2F%20C%2B%2B-blue.svg)](include/musir.h)
[![License: MIT](https://img.shields.io/badge/License-MIT-purple.svg)](LICENSE)

<p><em>Exact Rational Time (ℚ<sub>≥0</sub>) • 6-Way Lossless Hub-and-Spoke Translation • O(N log N) Suffix-Array Loop Discovery • O(n<sup>3</sup>) Hungarian Voice Separation • Standalone SVG Graph Topology • Native C-ABI</em></p>

</div>

---

## Table of Contents

- [Why MusIR?](#why-musir)
- [Hub-and-Spoke Architecture](#hub-and-spoke-architecture)
- [Mathematical Foundations](#mathematical-foundations)
- [Supported Languages & Formats](#supported-languages--formats)
  - [1. WSNL (Western Staff Notation Language)](#1-wsnl-western-staff-notation-language)
  - [2. SBML-LDE (Sparse Block-Matrix Language)](#2-sbml-lde-sparse-block-matrix-language)
  - [3. MLL (Multi-Linear Language: `MLL_abs` & `MLL_rel`)](#3-mll-multi-linear-language-mll_abs--mll_rel)
  - [4. GML (Graphical Music Language & Automatic Loop Discovery)](#4-gml-graphical-music-language--automatic-loop-discovery)
  - [5. MIDI & MusicXML 3.1](#5-midi--musicxml-31)
- [Automatic Loop Discovery & SVG Graph Rendering](#automatic-loop-discovery--svg-graph-rendering)
- [Throughput & Scaling Benchmarks](#throughput--scaling-benchmarks)
- [Complete CLI Reference](#complete-cli-reference)
- [Polyglot Embedding (C / C++ / Python)](#polyglot-embedding-c--c--python)
- [Diagnostic Matrix (33 Formal Codes)](#diagnostic-matrix-33-formal-codes)
- [Verification & Fuzz Testing](#verification--fuzz-testing)
- [Workspace Layout](#workspace-layout)
- [Roadmap](#roadmap)
- [Citation](#citation)
- [License](#license)

---

## Why MusIR?

Symbolic music software traditionally suffers from three chronic engineering problems:

1. **$O(n^2)$ Format Fragmentation:** Converting directly between $n$ formats (MIDI, MusicXML, piano rolls, staff DSLs, graph representations) requires $n(n-1)$ brittle pairwise scripts.
2. **Floating-Point Drift:** Triplets ($\frac{1}{12}$), quintuplets ($\frac{1}{20}$), and cross-barline ties accumulate rounding error in `f32`/`f64`, breaking quantization and voice alignment.
3. **Unverified Semantic Loss:** Most converters silently drop tied durations, break monophony, or shift onsets with no mathematical proof of preservation.

**MusIR** (*Music Intermediate Representation*) solves all three by introducing an **LLVM-style hub-and-spoke compiler architecture** written in pure, zero-dependency Rust (standard library only):

- Every front-end compiles into a single axiomatized **Universal Intermediate Representation ($\mathcal{M}$)** over **exact rational time ($\mathbb{Q}_{\ge 0}$)**.
- Every back-end lowers $\mathcal{M}$ to its target representation while obeying the **Axiom of Language Fidelity**:

$$\text{Dec}(\text{Enc}(\mathcal{M})) \cong_{\text{mus}} \mathcal{M} \iff d_{\text{cog}}\!\left(\mathcal{I}(\mathcal{M}),\, \mathcal{I}(\text{Dec}(\text{Enc}(\mathcal{M})))\right) = 0$$

---

## Hub-and-Spoke Architecture

```text
  External & Formal Front-Ends          Universal Core IR                 Target Back-Ends
  ============================    ==============================    ============================
  MIDI (.mid / SMF 0 & 1)    --\                                  /--> MIDI (.mid, exact LCM PPQN)
  MusicXML 3.1 (.musicxml)   ---+--> [   musir-core (IR: M)   ] --+--> MusicXML 3.1 (multi-voice)
  WSNL (.wsnl)               ---+    Exact Rational Time Q>=0     +--> WSNL (clefs + barline ties)
  SBML-LDE (.sbml)           ---+    Axioms 1-7 Validator         +--> SBML-LDE (4D sparse tensor)
  MLL (.mll / abs & rel)     ---+    4 Structural Invariants      +--> MLL (Hungarian voice sep.)
  GML (.gml)                 --/     Cognitive Distance d_cog     \--> GML (SA loops + DOT / SVG)
                                                |
                                                v
                                   musir-ffi (C-ABI cdylib)
                                 include/musir.h  |  Python / C / C++
```

Adding a new format requires only **one decoder** (`Dec`) and **one encoder** (`Enc`) against `musir-core` ($O(n)$ instead of $O(n^2)$), immediately unlocking verified translation to and from all other formats in the ecosystem.

---

## Mathematical Foundations

MusIR formalizes symbolic music according to *Mathematical Theory of Music (Chapters 1 & 4)*:

- **Exact Rational Time (`Rational`):** Reduced fractions $p/q \in \mathbb{Q}$ backed by `i64`/`i128` overflow-safe arithmetic and exact **Rational GCD** ($\gcd(a/b, c/d) = \gcd(a,c)/\operatorname{lcm}(b,d)$), making triplets, dotted values, and arbitrary polyrhythms bit-exact across unlimited chained conversions.
- **Formal Axioms 1–7 (`E-G001..W-G002`):** Validates auditory bounds, strict positive duration, velocity domain $[0,127]$, non-interference (Axiom 5: no overlapping identical pitches on the same instrument), silence validity (Axiom 6: $\mathcal{M} = \emptyset$), and tempo sanity.
- **The Four Structural Invariants ($\mathcal{I}$):**
  1. Note cardinality $|\mathcal{M}|$
  2. Melodic pitch-interval vector $\Delta p_i = p_{i+1} - p_i$
  3. Exact rational duration-ratio vector $r_i = d_{i+1} / d_i$
  4. Perceptual dynamic contour vector ($\prec, \succ, \approx$ under JND $\varepsilon_v = 5$)
- **Musical Isomorphism ($\cong_{\text{mus}}$) & Cognitive Edit Distance ($d_{\text{cog}}$):** Two scores are musically isomorphic iff their structural invariants match identically (invariant under uniform transposition and uniform tempo scaling). Deviations are quantified continuously via weighted edit distance $d_{\text{cog}}$ with exact $O(N)$ common prefix/suffix trimming.

---

## Supported Languages & Formats

### 1. WSNL (Western Staff Notation Language)

Hierarchical human-readable staff notation (`SCORE -> PART -> STAFF -> MEASURE -> VOICE`) with `REPEAT`, `VOLTA`, `JUMP` (`D.C.`, `D.S.`, `Fine`, custom labels) control-flow linearization, automatic treble/bass clef splitting, barline tie fusion (`start`/`both`/`stop`), and static validation (`E-W001..W-W001`).

```text
SCORE TEMPO=120 {
  PART "Piano" {
    STAFF id="upper" CLEF=G {
      MEASURE id="m1" TIME=4/4 REPEAT="start" {
        VOICE id="v1" {
          NOTE PITCH=C5 DURATION=1/2 DYNAMIC=f;
          NOTE PITCH=D5 DURATION=1/2 TIE=start;
        }
      }
      MEASURE id="m2" REPEAT="end" {
        VOICE id="v1" {
          NOTE PITCH=D5 DURATION=1/4 TIE=stop;
          CHORD { NOTE PITCH=E5 DURATION=3/4; NOTE PITCH=G5 DURATION=3/4; };
        }
      }
    }
  }
}
```

### 2. SBML-LDE (Sparse Block-Matrix Language)

A hyper-invariant 4D sparse block-matrix representation (`Instrument x Block x Pitch x Column`) designed for $O(1)$ random block access and ML/tensor pipelines. Each active cell encodes `(remaining_quanta, is_attack)[vel?]`, enabling local duration decoding without scanning forward across block boundaries and enforcing strict cross-block countdown validation (`E-S001..E-S008`).

```text
TEMPO 1/4;
BLOCK_WIDTH 4;
BPM 120;
INSTRUMENT Piano {
  BLOCK #1 {
    C4: [], [], (4,1)[96], (3,0);
    E4: (2,1), (1,0), [], [];
  }
  BLOCK #2 {
    C4: (2,0), (1,0), [], [];
    E4: [], [], [], [];
  }
}
```

### 3. MLL (Multi-Linear Language: `MLL_abs` & `MLL_rel`)

Polyphonic voice-stream language built around explicit synchronization nodes (`@A`, `@B`), branch statements, and chord desugaring.

- **Exact $O(n^3)$ Hungarian (Kuhn–Munkres) Voice Separation:** Automatically partitions polyphonic `MusicalSet` blocks into smooth monophonic voices using a 4-component cost function $C(N, u) = \lambda_1 d_t + \lambda_2 d_p + \lambda_3 d_v + \lambda_4 d_k$:

| Style Preset (`--preset`) | $\lambda_1$ (Time) | $\lambda_2$ (Pitch) | $\lambda_3$ (Velocity) | $\lambda_4$ (Keyboard) | Target Repertoire |
|---|---:|---:|---:|---:|---|
| **`baroque`** (default) | `0.2` | `0.5` | `0.1` | `0.2` | Fugues, inventions, contrapuntal lines |
| **`classical`** | `0.4` | `0.3` | `0.2` | `0.1` | Homophonic sonatas, Alberti accompaniment |
| **`romantic`** | `0.3` | `0.3` | `0.1` | `0.3` | Dense keyboard textures, wide arpeggiation |

- **Two Formal Variants:**
  - `MLL_abs` (Hyper-Invariant): Exact absolute pitches, rational durations, and velocities.
  - `MLL_rel` (`--rel`, Strictly Invariant): Encodes relative pitch intervals (`+4`, `-2`) and duration multipliers (`*1/2`, `*2`), producing **byte-for-byte identical output** under arbitrary uniform transposition and tempo scaling.

```text
BPM 120;
INSTRUMENT Piano;
@A: 1(C5:1/4), 2(rest:1/4), 3(rest:1/4)
1: D5:1/4
1: E5:1/4
1: F5:1/4
@B: 2(C5:1/4)
1: G5:1/4
2: D5:1/4
```

### 4. GML (Graphical Music Language & Automatic Loop Discovery)

A multi-page directed graph language where each instrument occupies an independent page with sequential (`->`), simultaneous (`=>`), conditional (`-->`), and `continue` edges, plus first-class **Simple Loops** and **Transformed Loops** (`transform @target`).

- **Static Graph Verification (`E-GML001..W-GML001`):** Uses **Tarjan's Strongly Connected Components** algorithm to verify loop connectivity and order-preserving subgraph isomorphism to validate transformed loops.
- **Concurrent Performer VM:** Deterministic, deadlock-free multi-thread execution over all pages.
- **$O(N \log N)$ Loop Discovery Engine:** Uses a **Counting-Sort Prefix-Doubling Suffix Array + Kasai LCP** array to discover exact tandem repeats in $O(1)$ per suffix-array pair and links consecutive motifs that differ by a uniform pitch shift, duration scaling (augmentation/diminution), or velocity shift.

### 5. MIDI & MusicXML 3.1

- **`musir-midi`:** Zero-dependency SMF Type 0/1 parser and encoder. Automatically computes exact `LCM`-based PPQN, supports Running Status, velocity-0 Note-Off, multi-track tempo maps, and enforces Axiom 5 on overlapping same-key triggers.
- **`musir-musicxml`:** Zero-dependency MusicXML 3.1 (`score-partwise`) codec with exact rational `<divisions>`, multi-voice `<backup>`/`<forward>`, `<chord/>`, `<alter>`, and arbitrary multi-measure `<tie>` handling in linear $O(N + M)$ time.

---

## Automatic Loop Discovery & SVG Graph Rendering

Given an evolving ostinato (`examples/ostinato_variation.mll`), MusIR discovers both the repeating motif and its $+5$ semitone **Transformed Loop** (`@L1 -> @L2`) and renders standalone dark-theme SVG or Graphviz DOT directly with zero external tools:

```bash
musir loops examples/ostinato_variation.mll
musir graph examples/ostinato_variation.mll assets/ostinato_gml.svg
musir graph examples/drum_loop.gml assets/drum_loop_gml.svg
```

### Evolving Ostinato (`assets/ostinato_gml.svg` — 2.38x compression, `+5` semitone transform)

![Ostinato GML Topology](assets/ostinato_gml.svg)

### Multi-Loop Drum Groove (`assets/drum_loop_gml.svg` — 3.20x compression)

![Drum Loop GML Topology](assets/drum_loop_gml.svg)

---

## Throughput & Scaling Benchmarks

Measured via `musir bench` (`cargo build --release --workspace`) executing a full **Encode + Decode** round-trip with verified exact note-count preservation across all 6 codecs:

| Codec (Encode + Decode) | 2,000 Notes | 10,000 Notes | 20,000 Notes | Peak Throughput | 20k Output Size | Scaling |
|---|---:|---:|---:|---:|---:|---|
| **MIDI** | `0.90 ms` | `4.17 ms` | **`8.34 ms`** | **2,397,967 notes/s** | `170,057 B` | $O(N)$ |
| **GML** *(SA Loops + VM)* | `1.79 ms` | `6.70 ms` | **`12.69 ms`** | **1,576,317 notes/s** | **`6,002 B`** *(145.99x)* | $O(N \log N)$ |
| **MLL** *(Hungarian)* | `3.17 ms` | `16.93 ms` | **`34.18 ms`** | **585,129 notes/s** | `407,875 B` | $O(N)$ |
| **WSNL** | `3.38 ms` | `16.08 ms` | **`34.69 ms`** | **576,470 notes/s** | `1,115,229 B` | $O(N + M)$ |
| **MusicXML 3.1** | `4.98 ms` | `21.74 ms` | **`47.65 ms`** | **419,715 notes/s** | `2,550,603 B` | $O(N + M)$ |
| **SBML-LDE** | `8.85 ms` | `47.88 ms` | **`102.94 ms`** | **194,296 notes/s** | `1,713,976 B` | $O(N + B)$ |

> Note: On repetitive polyphonic scores, GML's Suffix-Array loop engine achieves **145.99x structural compression** (turning a 170 KB MIDI file into a 6 KB executable graph) while running at over **1.57 million notes/sec**.

---

## Complete CLI Reference

### Build from Source

```bash
git clone https://github.com/HesamAhadi/MusIR.git
cd MusIR
cargo test --workspace --release
cargo build --release --workspace
```

### Commands

| Command | Description |
|---|---|
| `musir demo` | Runs the complete 6-way lossless chain (`MIDI -> MusicXML -> SBML -> MLL -> GML -> WSNL`) and checks $d_{\text{cog}} = 0$ |
| `musir info <file>` | Inspects note count, instruments, BPM, exact total duration, rational time quantum, vocabulary $K_{\mathcal{M}}$, and multiplicity $\mu$ |
| `musir validate <file>` | Runs front-end semantic validation + Core IR Axioms 1–7 (`E-G001..W-G002`) |
| `musir convert <in> <out> [flags]` | Translates between any two supported formats (`.mid`, `.musicxml`/`.xml`, `.wsnl`, `.sbml`, `.mll`, `.gml`). Flags: `--preset baroque\|classical\|romantic`, `--rel` |
| `musir verify-roundtrip <file>` | Verifies the Axiom of Language Fidelity across **all 6 formats** simultaneously |
| `musir diff-cog <fileA> <fileB>` | Computes cross-format Musical Isomorphism ($\cong_{\text{mus}}$) and Cognitive Edit Distance ($d_{\text{cog}}$) |
| `musir loops <file>` | Runs $O(N \log N)$ Suffix-Array discovery of Simple & Transformed Loops with compression report |
| `musir graph <in> <out.dot\|out.svg>` | Exports the discovered GML topology to Graphviz DOT or standalone SVG |
| `musir bench [N]` | Benchmarks full Encode + Decode throughput across all 6 codecs on `N` polyphonic notes |

### Quick CLI Examples

```bash
# Verify 6-way lossless round-trip fidelity (all 6 codecs -> d_cog == 0.000000)
musir verify-roundtrip examples/fugue_snippet.wsnl

# Convert MIDI -> MusicXML, Baroque MLL, or strictly transposition-invariant MLL_rel
musir convert examples/fugue_snippet.wsnl out.mid
musir convert out.mid out.musicxml
musir convert out.mid out_baroque.mll --preset baroque
musir convert out.mid out_invariant.mll --rel

# Cross-format mathematical comparison
musir diff-cog examples/fugue_snippet.wsnl out.musicxml

# Automatic loop discovery and standalone SVG export
musir loops examples/ostinato_variation.mll
musir graph examples/ostinato_variation.mll ostinato.svg
```

---

## Polyglot Embedding (C / C++ / Python)

Building the workspace produces a native dynamic library (`musir_ffi.dll` on Windows, `libmusir_ffi.so` on Linux, `libmusir_ffi.dylib` on macOS) paired with [`include/musir.h`](include/musir.h).

### C / C++ Example ([`examples/c_embed.c`](examples/c_embed.c))

```c
#include <stdio.h>
#include "musir.h"

int main(void) {
    const char* mll = "BPM 120;\n1: C4: 1/4\n1: E4: 1/4\n1: G4: 1/4\n";
    char* gml = musir_convert_text("mll", "gml", mll);
    char* svg = musir_render_gml_svg("mll", mll);
    double dcog = musir_cognitive_distance("mll", mll, "gml", gml);

    printf("MusIR v%s | d_cog = %.6f\n%s\n", musir_version(), dcog, gml);

    musir_free_string(gml);
    musir_free_string(svg);
    return 0;
}
```

### Python (`ctypes`) Example

```python
import ctypes

dll = ctypes.CDLL("./target/release/musir_ffi.dll")  # or libmusir_ffi.so / .dylib
dll.musir_version.restype = ctypes.c_char_p
dll.musir_convert_text.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p]
dll.musir_convert_text.restype = ctypes.c_void_p
dll.musir_cognitive_distance.argtypes = [ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p, ctypes.c_char_p]
dll.musir_cognitive_distance.restype = ctypes.c_double
dll.musir_free_string.argtypes = [ctypes.c_void_p]

mll = b"BPM 120;\n1: C4: 1/4\n1: E4: 1/4\n1: G4: 1/4\n"
gml_ptr = dll.musir_convert_text(b"mll", b"gml", mll)
gml_text = ctypes.string_at(gml_ptr).decode("utf-8")
dcog = dll.musir_cognitive_distance(b"mll", mll, b"gml", gml_text.encode("utf-8"))
dll.musir_free_string(gml_ptr)

print(f"MusIR v{dll.musir_version().decode()} | d_cog={dcog:.6f}")
print(gml_text)
```

---

## Diagnostic Matrix (33 Formal Codes)

Every front-end and core pass emits structured diagnostics with severity, code, source location, and human-readable explanation:

| Domain | Codes | Validated Invariants |
|---|---|---|
| **Core IR ($\mathcal{M}$)** | `E-G001`–`E-G006`, `W-G001`–`W-G002` | Instrument range, Axiom 5 key overlap, MIDI pitch bounds, strictly positive duration, velocity $[0,127]$, duplicate events, auditory extremes, tempo bounds |
| **WSNL** | `E-W001`–`E-W006`, `W-W001` | Unique IDs, initial time signature, exact measure-duration sum, matched barline ties, valid jump/repeat labels, clef pitch range, missing dynamic defaults |
| **SBML-LDE** | `E-S001`–`E-S008` | Cross-block countdown continuity, double attack prevention, spurious sustain detection, mechanical release separation, consistent block row/column dimensions, consecutive block indices, header uniqueness |
| **MLL** | `E-M001`, `E-M004`, `E-M005`, `W-M001` | Node declaration before use, valid `VoiceID` / implicit continuation, strict per-voice monophony ($O(\log N)$ interval guard), large melodic leap warning ($> 12$ semitones) |
| **GML** | `E-GML001`–`E-GML006`, `W-GML001` | Tarjan SCC loop strong connectivity, transformed-loop subgraph isomorphism, strict page independence, start vertex existence (in-degree 0), unique labels, valid edge targets, dead-vertex continuation warning |

---

## Verification & Fuzz Testing

`crates/musir-tests` enforces production-grade reliability across the entire workspace (`cargo test --workspace --release` completes in **< 0.6s** with zero warnings under `cargo clippy --workspace --all-targets -- -D warnings`):

- **500-Score 6-Way Polyphonic Fuzzing (3,000 full round-trips):** Deterministic polyphonic scores mixing binary (`1/16..1/2`), dotted (`3/8`), and triplet (`1/12`, `1/6`) grids, cross-barline notes, chords, rests, and repeating motifs across all 3 Hungarian voice presets. Every single round-trip asserts exact pitch/onset/duration equality and $d_{\text{cog}} = 0.0$.
- **12-Hop Chained Translation Zero-Drift Test:** 25 random polyphonic pieces run through two full revolutions of all 6 codecs consecutively (`MIDI -> MusicXML -> WSNL -> SBML -> MLL -> GML -> ...`) with zero accumulated drift.
- **20,000-Note Symphony Stress Test:** Full 6-way round-trip verification on a 20,000-note polyphonic work.
- **400 Adversarial & Malformed Payloads:** 200 random binary MIDI buffers + 200 symbol-heavy text payloads confirming zero panics and zero OOM loops across all 6 parsers.
- **Real-World SMF Type-0 Torture Test:** Hand-crafted binary MIDI testing Running Status, velocity-0 Note-Off, Program Change, Tempo Meta events, and self-overlapping same-key triggers.
- **Full 33-Code Diagnostic Coverage & FFI Null-Pointer Safety:** Triggers and verifies all 33 formal diagnostic codes plus UTF-8 BOM stripping and safe `NULL` handling across `musir-ffi`.

---

## Workspace Layout

```text
MusIR/
├── Cargo.toml                  # Zero-dependency Cargo workspace (10 crates)
├── include/musir.h             # Standard C/C++ FFI header
├── assets/                     # Generated standalone GML SVG diagrams
├── examples/                   # Runnable WSNL, MLL, GML & C embedding examples
├── .github/workflows/ci.yml    # Cross-platform CI (Linux, Windows, macOS)
└── crates/
    ├── musir-core/             # Rational math, Universal IR (M), Axioms 1-7, d_cog
    ├── musir-midi/             # Zero-dependency SMF Type 0/1 codec
    ├── musir-musicxml/         # Zero-dependency MusicXML 3.1 codec
    ├── musir-wsnl/             # Western Staff Notation Language compiler
    ├── musir-sbml/             # SBML-LDE 4D sparse block-matrix compiler
    ├── musir-mll/              # MLL_abs / MLL_rel & Hungarian voice separation
    ├── musir-gml/              # GML VM, Tarjan SCC, Suffix-Array loops & DOT/SVG
    ├── musir-ffi/              # C-ABI shared library (cdylib)
    ├── musir-cli/              # Unified `musir` command-line compiler
    └── musir-tests/            # Fuzzing, 12-hop, 20k-note & diagnostic test suite
```

---

## Roadmap

- **Phase 1 (v1.0.0 — Completed):** Universal IR ($\mathcal{M}$), exact rational time, Axioms 1–7, 6-way lossless codecs (`MIDI`, `MusicXML`, `WSNL`, `SBML-LDE`, `MLL`, `GML`), $O(N \log N)$ loop discovery, SVG topology rendering, C-ABI FFI, and 3,000+ round-trip fuzz verification.
- **Phase 2 (Planned):**
  - 4-Layer Musical Form Recognition Engine (Sonata, Fugue, Rondo, Theme & Variations, Free-Form Triangle, and Hybrid Form Decomposition).
  - Polynomial Geometry & Cognitive Trajectory Pipeline with direct SVG visualization.
  - WebAssembly (`wasm32`) target for live browser-based interactive GML/MLL compilation.

---

## Citation

If you use **MusIR** or its formal language specifications in academic work, please cite [`CITATION.cff`](CITATION.cff):

```bibtex
@software{ahadi2026musir,
  author       = {Ahadi, Hesamodin},
  title        = {MusIR: A Zero-Dependency Hub-and-Spoke Compiler Ecosystem and Universal Intermediate Representation for Symbolic Music},
  version      = {1.0.0},
  year         = {2026},
  url          = {https://github.com/HesamAhadi/MusIR},
  license      = {MIT}
}
```

---

## License

Released under the [MIT License](LICENSE).
