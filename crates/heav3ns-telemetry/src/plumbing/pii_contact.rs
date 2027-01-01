// [LAYER: PLUMBING]
//! Compatibility re-export facade for contact & labeled-ID PII detectors.

pub use crate::plumbing::pii_email::{scan_emails, scan_obfuscated_emails};
pub use crate::plumbing::pii_phone_label::{scan_labeled_ids, scan_phones};
