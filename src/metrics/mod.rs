//! Charter §3.1.4, §3.4 & §8 Yardsticks: surprisal null models, MDL $L$, and scorecards.

pub mod mdl;
pub mod null_model;
pub mod point_forecast;
pub mod scorecard;

pub use mdl::{
    CircuitDescriptionAllocation, ComparableExternalMdlBreakdown, ExternalStreamMdlScorer,
    MacroDef, MacroNode, MdlBreakdown, NullCalibratedMdlError, PaletteCircuit, PaletteMdlError,
    SubgraphInstance, WholeGraphReencodingCost, allocate_circuit_description_bits,
    circuit_code_bits, circuit_code_bits_with_tax, circuit_node_description_debts, compute_mdl,
    compute_mdl_with_tax, elias_gamma_bits, evaluate_whole_graph_reencoding,
    expand_macros_to_primitives, facts_code_bits, kt_binary_sequence_bits,
    null_calibrated_mdl_delta, palette_circuit_code_bits_with_tax, palette_description_bits,
    replace_disjoint_subgraphs_with_macro, validate_macro_def,
};
pub use null_model::{NullModel, NullModelKind};
pub use point_forecast::PointForecastScorer;
pub use scorecard::{BudgetAccountingMode, ChannelScorecard, Scorecard};
