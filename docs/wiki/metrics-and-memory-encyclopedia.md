<!-- [LAYER: UI] -->
# Metrics & Memory Encyclopedia

<p align="center">
  <a href="README.md">Wiki Hub</a> ·
  <a href="../papers/ascendant-intelligence.md">Ascendant Intelligence</a> ·
  <a href="../papers/companion-brief.md">Companion Brief</a> ·
  <a href="../architecture/current.md">Architecture</a> ·
  <a href="../CONSTITUTION.md">Constitution</a>
</p>

Quantitative formulas, memory budgeting rules, spatial geometry equations, Bayesian confidence calibration, and Joyzoning stability indexing in **HEAV3NS-MICRO**.

---

## 1. Memory Budgeting & Arena Sizing (`REWIND`)

The default memory slab in [`src/domain/arena.rs`](../../src/domain/arena.rs) is initialized to:

$$\text{Capacity} = 16 \times 1024 \times 1024 \ \text{bytes} = 16{,}777{,}216 \ \text{bytes (16 MiB)}$$

| Threshold | Utilization | Action Taken |
| :--- | :--- | :--- |
| **Normal** | $0\% - 60\%$ ($0 - 9.6$ MiB) | Linear bump allocation proceeding normally. |
| **Warning** | $60\% - 80\%$ ($9.6 - 12.8$ MiB) | Automatic advisory logged; proactive compaction scheduled. |
| **Critical** | $80\% - 95\%$ ($12.8 - 15.2$ MiB) | Compaction triggered immediately across dialogue turns. |
| **Exhaustion** | $> 95\%$ ($> 15.2$ MiB) | Returns `ArenaOom`; turn aborted safely to protect host. |

---

## 2. Spatial Grounding & 2D Sweep-Line Occlusion Math (`COMPUTER USE`)

In [`src/plumbing/spatial_geometry.rs`](../../src/plumbing/spatial_geometry.rs) and [`src/domain/spatial_mediator.rs`](../../src/domain/spatial_mediator.rs):

### 15% Inset Safe Point
For a bounding box $R = [x, y, w, h]$ with margin $m = 0.15$:

$$P_{\text{safe}} = \left(\text{clamp}\left(x + \frac{w}{2}, \ x + m w, \ x + (1 - m)w\right), \ \text{clamp}\left(y + \frac{h}{2}, \ y + m h, \ y + (1 - m)h\right)\right)$$

### Exact Multi-Rectangle Occlusion Union
Given intersections $\{I_1, \dots, I_k\}$ where $I_j = R_{\text{target}} \cap R_{\text{occluder}, j}$, `calculate_rectangles_union_area` sorts unique $X$-coordinates $[x_0, x_1, \dots, x_p]$ and sweeps vertical slices $\Delta x_i = x_{i+1} - x_i$, merging overlapping $Y$-intervals $[y_{\text{start}}, y_{\text{end}}]$ in each slice:

$$\text{Area}\left(\bigcup_{j=1}^k I_j\right) = \sum_{i=0}^{p-1} \Delta x_i \cdot \text{MergedLength}_Y(x_i, x_{i+1})$$

---

## 3. `BROCCOLI` Laplace-Smoothed Confidence Calibration

In [`src/domain/types/learned_knowledge_types.rs`](../../src/domain/types/learned_knowledge_types.rs), each `LearnedInteractionPattern` updates its confidence after every verified execution outcome ($S$ successes, $F$ failures):

$$C(S, F) = \text{clamp}\left(\frac{S + 1}{S + F + 2}, \ 0.10, \ 0.99\right)$$

---

## 4. FNV-1a 32-Bit Hash Specification (`REWIND` & `SPIDER`)

Used for `VfsDiskBaseline` fingerprinting and `EnvironmentalObservation` frame hashing (`frame_hash`):
- **Offset Basis**: `0x811c9dc5` ($2{,}166{,}136{,}261$)
- **FNV Prime**: `0x01000193` ($16{,}777{,}619$)

$$\text{hash} \leftarrow (\text{hash} \oplus b_i) \times \text{Prime} \pmod{2^{32}}$$

---

## 5. Joyzoning Stability Index ($SI$) & Structural Entropy ($E_S$)

Across all audited workspace files (`0` Joyzoning violations, `100.0%` SPOTLESS Repo Rot):
1. **Depth**: `0` (all relative imports $\le 3$ levels).
2. **Naming**: `0` (100% PGA alignment between directory path and `[LAYER]` header).
3. **Orphan**: `0` (zero unreferenced modules).
4. **Coupling**: `0` (zero cross-zone leaks, zero domain I/O, 50+ formal `I<Name>` traits).
5. **Complexity**: `0.0189` ($E_S = 0.0038$, all files `< 800` lines Tier 1 Optimal).

$$SI = 100\% \quad (\text{Grade: A+ — SOVEREIGN})$$

---

## 6. REAP Constrained-Edge Running-Max Theorem, Struct Budgets & CUA Profiler (`ADR-0042`)

In [`src/plumbing/latency_window.rs`](../../src/plumbing/latency_window.rs), `StaticLatencyWindow<256>` avoids $O(N \log N)$ sorting on every healthy interactive sample by exploiting the exact monotonicity bound:

$$\max_{i \in [0, n)} x_i < \tau \implies \text{quantile}_{p}\!\left(\{x_i\}\right) \le \max_{i} x_i < \tau \quad \forall\, p \in (0, 100]$$

Compile-time `T4` struct layout budgets enforced in [`tests/reap_zero_alloc_gate.rs`](../../tests/reap_zero_alloc_gate.rs):
- `size_of::<ReadyEntry>() <= 16` B (`4` entries per 64-byte cache line)
- `size_of::<DelayedEntry>() <= 24` B
- `size_of::<TerminalEntry>() <= 16` B
- `size_of::<CompositeCycleKey>() <= 32` B (`2` keys per 64-byte cache line; `2 KiB` total for `[CompositeCycleKey; 64]`)

### Typed Zero-`Value` CDP `AXNode` & 50-Step Release CUA Profile (`tests/reap_cua_profiler_bench.rs`)

Measured on Apple Silicon (`aarch64`, `--release`, `/usr/bin/time -l`, synthetic 4,500-node / `1,517 KB` Chrome `Accessibility.getFullAXTree` + `1280×720` RGBA frames):

| Workload | Legacy Baseline | Typed / L1-Streaming | Delta |
| :--- | :---: | :---: | :---: |
| 4,500-node CDP `AXTree` allocs | `189,376` | **`8,531`** | **`22.20×` fewer (`-95.5%`)** |
| 4,500-node CDP `AXTree` bytes | `28,677 KB` | **`7,220 KB`** | **`3.97×` less (`-21.5 MB`)** |
| 4,500-node CDP `AXTree` latency | `15.45 ms` | **`4.31 ms`** | **`3.58×` faster** |
| 50-step `parse_visual_regions_rgba` | `24.40 ms` | **`15.00 ms`** | **`1.63×` faster** |
| 50-step CUA end-to-end wall time | `268.18 ms` | **`209.54 ms`** (`4.191 ms/step`) | **`1.28×` faster (`-21.9%`)** |
| 50-step retired instructions / cycles | `3.983B` / `894.4M` | **`3.472B` / `801.4M`** | **`-12.8%` inst / `-10.4%` cycles** |

See [`VALIDATION_REPORT.md`](../../VALIDATION_REPORT.md) for reproducible local benchmark commands.
