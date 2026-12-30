# Changelog

All notable changes to **MusIR** will be documented in this file.

## [1.0.0] - 2026-12-31

### Added
- **`musir-core`**: Exact `i64`/`i128` rational arithmetic (`Rational`) with Rational GCD, Universal Intermediate Representation ($\mathcal{M}$), Axioms 1-7 validator (`E-G001..W-G002`), structural skeleton extractor, 4 structural invariants, Musical Isomorphism ($\cong_{\text{mus}}$), and $O(N)$-fast-path Cognitive Edit Distance ($d_{\text{cog}}$).
- **`musir-midi`**: Zero-dependency SMF Type 0/1 binary codec with exact `LCM`-selected PPQN, Running Status support, velocity-0 Note-Off handling, and Axiom 5 overlap resolution.
- **`musir-musicxml`**: Zero-dependency MusicXML 3.1 (`score-partwise`) codec with multi-voice `<backup>`/`<forward>`, `<chord/>`, `<alter>`, and multi-measure `<tie>` fusion/splitting in linear $O(N + M)$ time.
- **`musir-wsnl`**: Hierarchical Western Staff Notation Language (`SCORE/PART/STAFF/MEASURE/VOICE`) compiler with `REPEAT`/`VOLTA`/`JUMP` control-flow linearization, automatic clef splitting, barline tie handling, and static semantic diagnostics (`E-W001..W-W001`).
- **`musir-sbml`**: Sparse Block-Matrix Language with Local Duration Encoding (`SBML-LDE`) compiler featuring a 4D sparse block tensor with $O(1)$ block lookup, cross-block countdown validation (`E-S001..E-S008`), and automatic `RELEASE_SEPARATION` handling.
- **`musir-mll`**: Multi-Linear Language (`MLL_abs` hyper-invariant and `MLL_rel` transposition/tempo-invariant) compiler with synchronization nodes (`@Node`), chord desugaring, exact $O(n^3)$ Hungarian (Kuhn-Munkres) bipartite voice separation (Baroque, Classical, Romantic presets), and $O(\log N)$ monophony validation (`E-M001..W-M001`).
- **`musir-gml`**: Graphical Music Language (`GML`) multi-page directed graph compiler featuring a concurrent deadlock-free Performer VM, Tarjan SCC strong-connectivity and loop-isomorphism validation (`E-GML001..W-GML001`), $O(N \log N)$ Counting-Sort Suffix Array + Kasai LCP discovery of Simple & Transformed Loops, and zero-dependency Graphviz DOT / standalone dark-theme SVG rendering.
- **`musir-ffi`**: Native `cdylib` C-ABI library (`include/musir.h`, `examples/c_embed.c`) verified with Python `ctypes` and null-pointer safety tests.
- **`musir-cli`**: Unified `musir` binary supporting `demo`, `info`, `validate`, `convert`, `verify-roundtrip`, `diff-cog`, `loops`, `graph`, and `bench`.
- **`musir-tests`**: Exhaustive verification suite covering 500-score 6-way fuzzing (3,000 roundtrips), 12-hop chained zero-drift translation, 20,000-note symphony stress test, 400 adversarial anti-panic payloads, multi-instrument ensembles, real SMF Type-0 torture tests, UTF-8 BOM handling, and all 33 Appendix-I diagnostics.
