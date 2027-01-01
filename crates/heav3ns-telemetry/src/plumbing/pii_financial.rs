// [LAYER: PLUMBING]
//! Compatibility re-export facade for financial PII detectors (`pii_ssn_card` + `pii_bank`).

pub use crate::plumbing::pii_bank::{is_valid_aba_routing, is_valid_iban, scan_ibans};
pub use crate::plumbing::pii_ssn_card::{
    is_valid_luhn_card, is_valid_ssn, scan_luhn_cards, scan_ssns,
};
