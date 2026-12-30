# MusIR — An LLVM-Style Compiler Ecosystem for Symbolic Music

[![Rust](https://img.shields.io/badge/Rust-Zero%20Dependencies-orange.svg)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![C-ABI](https://img.shields.io/badge/FFI-C--ABI%20cdylib-green.svg)](include/musir.h)

**MusIR** (*Music Intermediate Representation*) is a zero-dependency Rust compiler workspace implementing a formal, hub-and-spoke symbolic music ecosystem based on *Mathematical Theory of Music (Chapters 1 & 4)*.

Instead of maintaining $O(n^2)$ ad-hoc converters between music formats, every front-end decodes into a single mathematically axiomatized **Universal Intermediate Representation ($\mathcal{M}$)** using **exact rational time** ($\mathbb{Q}_{\ge 0}$), and every back-end encodes from $\mathcal{M}$ while preserving the **Axiom of Language Fidelity** ($\text{Dec}(\text{Enc}(\mathcal{M})) \cong_{\text{mus}} \mathcal{M}$, cognitive edit distance $d_{\text{cog}} = 0$).

---

## Hub-and-Spoke Architecture

```text
                    +-------------------------------------+
   MIDI (.mid) <--->|                                     |<---> SBML-LDE (.sbml)
MusicXML (.xml)<--->|   MusIR Core (Universal IR: M)      |<---> MLL (.mll / abs & rel)
   WSNL (.wsnl)<--->|  Exact Rational Time + Axioms 1-7   |<---> GML (.gml / loops+SVG)
                    |  Invariants + d_cog + E-G001..W-W001|
                    +------------------+------------------+
                                       |
                           C-ABI FFI (include/musir.h)
```

### Workspace Crates (Zero External Dependencies)

| Crate | Format | Class | Key Algorithms & Capabilities |
|---|---|---|---|
| **`musir-core`** | Universal IR ($\mathcal{M}$) | Core IR | Exact `i64`/`i128` `Rational` arithmetic & Rational GCD, Axioms 1-7 validator (`E-G001..W-G002`), 4 Structural Invariants, Musical Isomorphism ($\cong_{\text{mus}}$), Cognitive Edit Distance ($d_{\text{cog}}$) |
| **`musir-sbml`** | **SBML-LDE** (`.sbml`) | Hyper-Invariant | 4D Sparse Block Tensor with $O(1)$ random block access, local countdown $(x,\alpha)$ validation across block boundaries (`E-S001..E-S008`) |
| **`musir-mll`** | **MLL** (`.mll`) | Invariant (`MLL_rel`) & Hyper-Invariant (`MLL_abs`) | Multi-linear polyphonic sync-node graph (`@Node`), chord desugaring, exact $O(n^3)$ **Hungarian (Kuhn-Munkres) bipartite voice-leading encoder** with Baroque/Classical/Romantic presets (`E-M001..W-M001`) |
| **`musir-gml`** | **GML** (`.gml`) | Graph / Loop-Oriented | Concurrent deadlock-free **Performer VM**, **Tarjan SCC** strong-connectivity & loop-isomorphism validator (`E-GML001..W-GML001`), **$O(N \log N)$ Counting-Sort Suffix Array + Kasai LCP** discovery of Simple & Transformed Loops, zero-dependency **Graphviz DOT & SVG** renderer |
| **`musir-wsnl`** | **WSNL** (`.wsnl`) | Descriptive Staff | Hierarchical `SCORE/PART/STAFF/MEASURE/VOICE` compiler, `REPEAT`/`VOLTA`/`JUMP` control-flow linearization, barline tie fusion (`E-W001..W-W001`) |
| **`musir-midi`** | **MIDI** (`.mid`) | External Binary | Zero-dependency SMF Type 0/1 codec with exact `LCM`-chosen PPQN |
| **`musir-musicxml`** | **MusicXML 3.1** (`.musicxml`) | External Score | Zero-dependency `score-partwise` codec with multi-voice `<backup>`, `<chord/>`, and exact barline ties |
| **`musir-ffi`** | **C-ABI** (`include/musir.h`) | Foreign Interface | Native `cdylib` exposing format conversion, SVG rendering, and $d_{\text{cog}}$ to C, C++, Python, and Go |
| **`musir-tests`** | Test Suite | Verification | 500-score 6-way fuzzing (3,000 roundtrips), 12-hop chained zero-drift test, 20k-note symphony stress test, 400 adversarial anti-panic payloads, and full 33-code Appendix-I diagnostic matrix |

---

## Automatic Loop Discovery & GML Graph Rendering

Given an evolving ostinato (`examples/ostinato_variation.mll`), MusIR automatically detects both the repeating motif and its $+5$ semitone **Transformed Loop** using its $O(N \log N)$ Suffix-Array engine and renders the GML topology directly to standalone SVG:

```bash
musir loops examples/ostinato_variation.mll
musir graph examples/ostinato_variation.mll assets/ostinato_gml.svg
```

![GML Topology Diagram](assets/ostinato_gml.svg)

---

## Throughput Benchmarks (20,000 Polyphonic Notes, `--release`)

Measured via `musir bench 20000` (full round-trip **Encode + Decode** with verified exact note-count preservation):

| Codec | Round-Trip Time (20k notes) | Throughput (notes/sec) | Output Size | Highlights |
|---|---:|---:|---:|---|
| **MIDI** | `8.28 ms` | **2,416,101** | `170,057 B` | Exact `LCM` PPQN rational timing |
| **GML** | `12.57 ms` | **1,591,191** | `6,002 B` | **145.99x** structural loop compression |
| **MLL** | `33.95 ms` | **589,157** | `407,875 B` | $O(n^3)$ Hungarian bipartite voice separation |
| **WSNL** | `37.31 ms` | **536,117** | `1,115,229 B` | Barline tie splitting & clef separation |
| **MusicXML 3.1** | `45.22 ms` | **442,321** | `2,550,603 B` | Multi-voice `<backup>` & barline `<tie>` |
| **SBML-LDE** | `103.18 ms` | **193,845** | `1,713,976 B` | 4D sparse block tensor with $O(1)$ block access |

---

## Quick Start

```bash
git clone https://github.com/HesamAhadi/MusIR.git
cd MusIR
cargo test --workspace --release
cargo build --release --workspace
```

### CLI Examples

```bash
# Run the complete 6-way lossless chain demo
cargo run --release -p musir-cli -- demo

# Verify Axiom of Language Fidelity across all 6 formats (d_cog == 0.000000)
cargo run --release -p musir-cli -- verify-roundtrip examples/fugue_snippet.wsnl

# Convert between any two formats (with Hungarian presets or invariant MLL_rel)
cargo run --release -p musir-cli -- convert examples/fugue_snippet.wsnl out.mid
cargo run --release -p musir-cli -- convert out.mid out.mll --preset baroque
cargo run --release -p musir-cli -- convert out.mid out_invariant.mll --rel
cargo run --release -p musir-cli -- convert out.mid out.musicxml

# Compare structural isomorphism and cognitive edit distance across formats
cargo run --release -p musir-cli -- diff-cog examples/fugue_snippet.wsnl out.musicxml

# Discover simple & transformed loops and export DOT/SVG topology
cargo run --release -p musir-cli -- loops examples/ostinato_variation.mll
cargo run --release -p musir-cli -- graph examples/ostinato_variation.mll out.svg

# Run throughput benchmark
cargo run --release -p musir-cli -- bench 20000
```

### C / C++ Embedding (`include/musir.h`)

See [`examples/c_embed.c`](examples/c_embed.c) for a complete runnable example linking against `musir_ffi`.

## License

MIT License — see [LICENSE](LICENSE).
