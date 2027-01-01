// [LAYER: PLUMBING]
//! Pure stateless RLM span DAG validator & topological normalizer (0% I/O).
//! Detects and breaks `parent_span_id` cycles, reparents orphaned spans cleanly to root,
//! and recomputes true topological recursion depth to prevent depth spoofing.

use std::collections::{BTreeMap, BTreeSet};

/// Result of validating and topologically normalizing an RLM span parent graph.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormalizedSpanGraph {
    pub normalized_ids: Vec<String>,
    pub normalized_parents: Vec<Option<String>>,
    pub normalized_parent_indices: Vec<Option<usize>>,
    pub normalized_depths: Vec<usize>,
    pub cycles_broken: usize,
    pub orphans_reparented: usize,
    pub duplicate_ids_deduped: usize,
}

/// Validates a list of `(span_id, parent_span_id)` pairs, deterministically deduplicating
/// colliding `span_id`s, breaking cycles, reparenting orphans to root (`None`), and computing
/// true topological depths (`0..=16`).
pub fn normalize_rlm_span_graph(edges: &[(String, Option<String>)]) -> NormalizedSpanGraph {
    if edges.is_empty() {
        return NormalizedSpanGraph {
            normalized_ids: Vec::new(),
            normalized_parents: Vec::new(),
            normalized_parent_indices: Vec::new(),
            normalized_depths: Vec::new(),
            cycles_broken: 0,
            orphans_reparented: 0,
            duplicate_ids_deduped: 0,
        };
    }

    let mut normalized_ids: Vec<String> = Vec::with_capacity(edges.len());
    let mut id_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut id_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut duplicate_ids_deduped = 0usize;

    for (idx, (raw_id, _)) in edges.iter().enumerate() {
        let count = id_counts.entry(raw_id.clone()).or_insert(0);
        let unique_id = if *count == 0 {
            raw_id.clone()
        } else {
            duplicate_ids_deduped += 1;
            format!("{raw_id}-dup-{}", *count)
        };
        *count += 1;
        id_to_idx.entry(unique_id.clone()).or_insert(idx);
        normalized_ids.push(unique_id);
    }

    let mut parents: Vec<Option<usize>> = Vec::with_capacity(edges.len());
    let mut orphans = 0usize;
    for (idx, (_, parent_opt)) in edges.iter().enumerate() {
        match parent_opt.as_deref() {
            None => parents.push(None),
            Some(pid) => match id_to_idx.get(pid).copied() {
                Some(pidx) if pidx != idx => parents.push(Some(pidx)),
                Some(_) => {
                    // Self-loop broken immediately.
                    parents.push(None);
                }
                None => {
                    orphans += 1;
                    parents.push(None);
                }
            },
        }
    }

    // Break any cycle by walking parent pointers from each node.
    let mut cycles_broken = 0usize;
    for (start, (sid, pid)) in edges.iter().enumerate() {
        if pid.as_deref() == Some(sid.as_str()) && normalized_ids[start] == *sid {
            cycles_broken += 1;
            continue;
        }
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        let mut cur = start;
        seen.insert(cur);
        while let Some(p) = parents[cur] {
            if !seen.insert(p) {
                parents[cur] = None;
                cycles_broken += 1;
                break;
            }
            cur = p;
        }
    }

    let mut depths = Vec::with_capacity(edges.len());
    let mut parent_ids = Vec::with_capacity(edges.len());
    for i in 0..edges.len() {
        let mut d = 0usize;
        let mut cur = i;
        while let Some(p) = parents[cur] {
            d = d.saturating_add(1).min(16);
            cur = p;
        }
        depths.push(d);
        parent_ids.push(parents[i].map(|p| normalized_ids[p].clone()));
    }

    NormalizedSpanGraph {
        normalized_ids,
        normalized_parents: parent_ids,
        normalized_parent_indices: parents,
        normalized_depths: depths,
        cycles_broken,
        orphans_reparented: orphans,
        duplicate_ids_deduped,
    }
}
