// [LAYER: PLUMBING]
//! Compatibility re-export facade for host-path redaction and zero-value JSON shape projection.

pub use crate::plumbing::host_path_redactor::{
    contains_host_path_or_url_secret, scrub_host_paths_and_urls,
};
pub use crate::plumbing::json_shape_projector::{count_bucket, project_json_shape, size_bucket};
