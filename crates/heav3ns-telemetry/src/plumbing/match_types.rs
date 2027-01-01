// [LAYER: PLUMBING]
//! Pure stateless byte-indexed match leaf types shared across PII and secret scanners (0% I/O).

/// A byte-indexed PII match discovered in untrusted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PiiMatch {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
}

/// A byte-indexed secret match discovered in untrusted text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMatch {
    pub start: usize,
    pub end: usize,
    pub kind: &'static str,
}
