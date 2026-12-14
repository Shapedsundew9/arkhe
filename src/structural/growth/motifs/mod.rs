use super::*;

mod palette;
mod screen;
mod sources;

pub(super) use palette::{
    materialize_macro_alt_with_comparator, materialize_macro_candidate_palette,
};
pub(crate) use screen::MacroScreenCache;
pub(super) use screen::{MacroScreenRequest, screen_macro_candidates_cached};
pub use sources::{generate_candidate_motifs, materialize_candidate, motif_is_cross_channel};
pub(super) use sources::{
    generate_candidate_motifs_with_affine, materialize_motif_with_stack, motif_any_source,
    motif_has_band_cross_feature, source_is_cross_channel,
};
