<!-- [LAYER: UI] -->
# HEAV3NS-MICRO Engineering Wiki

<p align="center">
  <a href="../README.md">Docs Hub</a> ·
  <a href="../../doc.md">Sovereign Charter (doc.md)</a> ·
  <a href="../papers/ascendant-intelligence.md">Ascendant Intelligence</a> ·
  <a href="../adr/README.md">ADRs</a> ·
  <a href="../playbooks/README.md">Playbooks</a> ·
  <a href="../postmortems/README.md">Postmortems</a> ·
  <a href="../kb/README.md">Knowledge Base</a> ·
  <a href="../GETTING_STARTED.md">Getting Started</a> ·
  <a href="../GLOSSARY.md">Glossary</a>
</p>

Welcome to the **HEAV3NS-MICRO Engineering Wiki**—the concept-first guide explaining how the seven sovereign pillars of **[`HEAV3NS — The Sovereign Intelligence Architecture`](../../doc.md)** (`HEAV3NS-MICRO`, `SPIDER`, `REWIND`, `BROCCOLI`, `SYNTHETIC SWARM`, `COMPUTER USE`, `THE HARNESS`) operate through mental models, Rust memory architecture, execution wave geometry, and structural metrics.

---

## Visual Substrate Topology

```mermaid
flowchart LR
  subgraph S1 ["1. Spatial Sovereignty (Joyzoning)"]
    Z["5 Canonical Zones · 0 Files > 800 Lines<br/>DOMAIN · CORE · INFRA · PLUMBING · UI"]
    C["Formal I* DIP Traits · 0 UI->Infra Edges"]
  end

  subgraph S2 ["2. REWIND, BROCCOLI & Security Perimeter"]
    A["Lazy 16-MiB Arena · Workspace CAS · CRC32 WAL<br/>Kernel-Confined Atomic Persistence"]
    J["Connect-Time SSRF & IMDS Defense<br/>Policy::none + no_proxy + Bounded Streams"]
  end

  subgraph S3 ["3. SPIDER, SWARM, CUA & THE HARNESS"]
    M["Grounded Spatial Action Mediation<br/>Pre-Action Grounding + Post-Action Verification"]
    V["SessionVfs & TransactionJournal<br/>Baseline Verification & Instant Undo"]
    W["DAG Wave Scheduler & 37 Native / 29 MCP Tools"]
  end

  S1 --> S2 --> S3
```

---

## Wiki Encyclopedia Chapters

| Chapter | Description | Target Audience |
| :--- | :--- | :--- |
| **[Mental Models (`mental-models.md`)](mental-models.md)** | Core mental models: *The Arena Slab (`REWIND`)*, *The Two-Phase VFS*, *The Wavefront (`THE HARNESS`)*, *The Self-Healing Parser (`HEAV3NS-MICRO`)*, *The Spatial Gate (`COMPUTER USE`)*, *The Spider & Broccoli Loop*, and *The Five Sovereign Rooms*. | Humans and AI agents onboarding to HEAV3NS-MICRO |
| **[Rust Substrate Architecture (`rust-substrate-architecture.md`)](rust-substrate-architecture.md)** | Deep dive into pointer arithmetic, lazy arena slab layout, memory alignment, zero-allocation parsing, and `"v": 1` stdio JSON-RPC IPC. | Systems programmers & performance engineers |
| **[Tool System & Execution Wavefront (`tool-system-and-execution-wavefront.md`)](tool-system-and-execution-wavefront.md)** | Concurrency geometry of the DAG wave scheduler, read/write barrier partitioning, and native tool specifications. | AI tool builders & runtime developers |
| **[Metrics & Memory Encyclopedia (`metrics-and-memory-encyclopedia.md`)](metrics-and-memory-encyclopedia.md)** | Formulas for token estimation, arena memory budgeting, FNV-1a hashing, confidence calibration, 2D occlusion union, and Joyzoning stability indexing. | Architects & contributors |
