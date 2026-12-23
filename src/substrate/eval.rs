//! Flat topological execution schedules: scalar (`1..=64` bits) and 64-lane bit-parallel ($k = 1$).
//!
//! Implements Charter §2.5 synchronous tick semantics and §9 evaluation backends with zero
//! heap allocations during stepping.

use std::fmt;

use crate::substrate::value::Width;

/// Error returned by evaluation backends when state/input dimensions or widths mismatch.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum EvalError {
    /// Attempted to construct [`BitParallel64State`] for a circuit with `width.bits() != 1`.
    UnsupportedBitParallelWidth { actual_bits: u8 },
    /// Attempted to construct [`BitParallel64State`] for a heterogeneous-width circuit.
    UnsupportedBitParallelHeterogeneous,
    /// Provided initial register slice length did not match `compiled.total_registers()`.
    RegisterCountMismatch { expected: usize, actual: usize },
    /// Provided input or output slice length did not match boundary port count.
    PortSliceMismatch {
        kind: &'static str,
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for EvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedBitParallelWidth { actual_bits } => write!(
                f,
                "BitParallel64State requires width k == 1, got k == {actual_bits}"
            ),
            Self::UnsupportedBitParallelHeterogeneous => write!(
                f,
                "BitParallel64State does not support heterogeneous-width circuits"
            ),
            Self::RegisterCountMismatch { expected, actual } => write!(
                f,
                "register slice length mismatch: expected {expected}, got {actual}"
            ),
            Self::PortSliceMismatch {
                kind,
                expected,
                actual,
            } => write!(
                f,
                "{kind} port slice length mismatch: expected {expected}, got {actual}"
            ),
        }
    }
}

impl std::error::Error for EvalError {}

/// Initialisation descriptor for a synchronous state register.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RegInit {
    pub(crate) initial_value: u64,
    pub(crate) is_explicit_delay: bool,
}

/// Multi-hop synchronous pipeline register chain for [`crate::substrate::circuit::WireDelayMode::TicksPerHop`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ShiftChain {
    pub(crate) src_wire: usize,
    pub(crate) base_reg: usize,
    pub(crate) hops: usize,
}

/// Single topologically ordered combinational instruction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CombOp {
    Add {
        lhs: usize,
        rhs: usize,
        out: usize,
        width: Width,
    },
    Sub {
        lhs: usize,
        rhs: usize,
        out: usize,
        width: Width,
    },
    Mul {
        lhs: usize,
        rhs: usize,
        out: usize,
        width: Width,
    },
    Eqz {
        arg: usize,
        out: usize,
        width: Width,
    },
    Split {
        arg: usize,
        out0: usize,
        out1: usize,
        width: Width,
    },
    Trunc {
        arg: usize,
        out: usize,
        dst_width: Width,
    },
    Ext {
        arg: usize,
        out: usize,
        dst_width: Width,
    },
}

/// Immutable, validated, topologically sorted execution plan for a [`crate::substrate::circuit::Circuit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompiledCircuit {
    width: Width,
    is_heterogeneous: bool,
    input_widths: Vec<Width>,
    output_widths: Vec<Width>,
    wire_widths: Vec<Width>,
    reg_widths: Vec<Width>,
    num_inputs: u16,
    num_outputs: u16,
    active_boundary_inputs: u16,
    num_wires: usize,
    reg_inits: Vec<RegInit>,
    explicit_delay_count: usize,
    delay_reads: Vec<(usize, usize)>,
    comb_ops: Vec<CombOp>,
    node_input_wires: Vec<Vec<usize>>,
    delay_latches: Vec<(usize, usize)>,
    shift_chains: Vec<ShiftChain>,
    output_drivers: Vec<Option<usize>>,
    action_drivers: Vec<Option<usize>>,
}

impl CompiledCircuit {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        width: Width,
        is_heterogeneous: bool,
        input_widths: Vec<Width>,
        output_widths: Vec<Width>,
        wire_widths: Vec<Width>,
        reg_widths: Vec<Width>,
        num_inputs: u16,
        num_outputs: u16,
        active_boundary_inputs: u16,
        num_wires: usize,
        reg_inits: Vec<RegInit>,
        delay_reads: Vec<(usize, usize)>,
        comb_ops: Vec<CombOp>,
        node_input_wires: Vec<Vec<usize>>,
        delay_latches: Vec<(usize, usize)>,
        shift_chains: Vec<ShiftChain>,
        output_drivers: Vec<Option<usize>>,
    ) -> Self {
        let explicit_delay_count = reg_inits.iter().filter(|r| r.is_explicit_delay).count();
        Self {
            width,
            is_heterogeneous,
            input_widths,
            output_widths,
            wire_widths,
            reg_widths,
            num_inputs,
            num_outputs,
            active_boundary_inputs,
            num_wires,
            reg_inits,
            explicit_delay_count,
            delay_reads,
            comb_ops,
            node_input_wires,
            delay_latches,
            shift_chains,
            output_drivers,
            action_drivers: Vec::new(),
        }
    }

    pub(crate) fn with_action_drivers(mut self, action_drivers: Vec<Option<usize>>) -> Self {
        self.action_drivers = action_drivers;
        self
    }

    /// Uniform (or ambient maximum) wire bit-width $k$.
    #[must_use]
    pub const fn width(&self) -> Width {
        self.width
    }

    /// Returns `true` iff the source circuit had heterogeneous widths or `Trunc`/`Ext` nodes.
    #[must_use]
    pub const fn is_heterogeneous(&self) -> bool {
        self.is_heterogeneous
    }

    /// Per-input boundary port bit-widths.
    #[must_use]
    pub fn input_widths(&self) -> &[Width] {
        &self.input_widths
    }

    /// Per-output boundary port bit-widths.
    #[must_use]
    pub fn output_widths(&self) -> &[Width] {
        &self.output_widths
    }

    /// Per-wire bit-widths (`0..num_wires`).
    #[must_use]
    pub fn wire_widths(&self) -> &[Width] {
        &self.wire_widths
    }

    /// Per-register bit-widths (`0..total_registers()`).
    #[must_use]
    pub fn reg_widths(&self) -> &[Width] {
        &self.reg_widths
    }

    /// Number of boundary input channels.
    #[must_use]
    pub const fn num_inputs(&self) -> u16 {
        self.num_inputs
    }

    /// Number of boundary output ports.
    #[must_use]
    pub const fn num_outputs(&self) -> u16 {
        self.num_outputs
    }

    /// Number of `BoundaryIn(c)` channels with a directed path to any output or state register.
    #[must_use]
    pub const fn active_boundary_input_count(&self) -> u16 {
        self.active_boundary_inputs
    }

    /// Returns `true` if at least one `BoundaryIn` channel reaches an output or state register.
    #[must_use]
    pub const fn uses_boundary_inputs(&self) -> bool {
        self.active_boundary_inputs > 0
    }

    /// Total number of synchronous state registers (`DELAY` primitives + wire-hop stages).
    #[must_use]
    pub fn total_registers(&self) -> usize {
        self.reg_inits.len()
    }

    /// Number of explicit `DELAY` registers (stored at indices `0..explicit_delay_count()`).
    #[must_use]
    pub const fn explicit_delay_count(&self) -> usize {
        self.explicit_delay_count
    }

    /// Number of combinational instructions executed per tick.
    #[must_use]
    pub fn comb_op_count(&self) -> usize {
        self.comb_ops.len()
    }

    pub(crate) fn comb_ops(&self) -> &[CombOp] {
        &self.comb_ops
    }

    pub(crate) fn node_input_wires(&self) -> &[Vec<usize>] {
        &self.node_input_wires
    }

    pub(crate) fn output_drivers(&self) -> &[Option<usize>] {
        &self.output_drivers
    }

    pub(crate) fn delay_latches(&self) -> &[(usize, usize)] {
        &self.delay_latches
    }

    pub(crate) fn shift_chains(&self) -> &[ShiftChain] {
        &self.shift_chains
    }

    pub(crate) fn delay_reads(&self) -> &[(usize, usize)] {
        &self.delay_reads
    }
}

/// Scalar execution state supporting any uniform width $1 \le k \le 64$.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScalarState {
    regs: Vec<u64>,
    wires: Vec<u64>,
}

impl ScalarState {
    /// Allocates and initialises a [`ScalarState`] from `compiled`'s declared register defaults.
    #[must_use]
    pub fn new(compiled: &CompiledCircuit) -> Self {
        let regs = compiled.reg_inits.iter().map(|r| r.initial_value).collect();
        let wires = vec![0u64; compiled.num_wires];
        Self { regs, wires }
    }

    /// Resets all state registers to the circuit's declared initial values.
    pub fn reset(&mut self, compiled: &CompiledCircuit) {
        assert_eq!(self.regs.len(), compiled.reg_inits.len());
        for (slot, init) in self.regs.iter_mut().zip(&compiled.reg_inits) {
            *slot = init.initial_value;
        }
        self.wires.fill(0);
    }

    /// Read-only view of all synchronous state registers (`0..total_registers()`).
    #[must_use]
    pub fn registers(&self) -> &[u64] {
        &self.regs
    }

    /// Values driving the action ports on the last [`Self::step`] (`0` if undriven). `step` writes
    /// predicting ports only, so these never reach a scorer or a loop-back input.
    #[must_use]
    pub fn action_values(&self, compiled: &CompiledCircuit) -> Vec<u64> {
        compiled
            .action_drivers
            .iter()
            .map(|driver| driver.map_or(0, |wire| self.wires[wire]))
            .collect()
    }

    /// Read-only snapshot of current input, register, and combinational wire values.
    #[must_use]
    pub fn wire_values(&self) -> &[u64] {
        &self.wires
    }

    /// Overwrites all synchronous state registers, masking each value to its register width.
    ///
    /// # Errors
    ///
    /// Returns [`EvalError::RegisterCountMismatch`] if `values.len() != compiled.total_registers()`.
    pub fn set_registers(
        &mut self,
        compiled: &CompiledCircuit,
        values: &[u64],
    ) -> Result<(), EvalError> {
        if values.len() != self.regs.len() {
            return Err(EvalError::RegisterCountMismatch {
                expected: self.regs.len(),
                actual: values.len(),
            });
        }
        for ((dst, &val), &rw) in self.regs.iter_mut().zip(values).zip(&compiled.reg_widths) {
            *dst = rw.normalize(val);
        }
        Ok(())
    }

    /// Advances the circuit by one synchronous tick in $O(N)$ with zero heap allocations.
    ///
    /// # Errors
    ///
    /// Returns [`EvalError::PortSliceMismatch`] if `inputs` or `outputs` lengths mismatch.
    pub fn step(
        &mut self,
        compiled: &CompiledCircuit,
        inputs: &[u64],
        outputs: &mut [u64],
    ) -> Result<(), EvalError> {
        let expected_in = usize::from(compiled.num_inputs);
        let expected_out = usize::from(compiled.num_outputs);
        if inputs.len() != expected_in {
            return Err(EvalError::PortSliceMismatch {
                kind: "input",
                expected: expected_in,
                actual: inputs.len(),
            });
        }
        if outputs.len() != expected_out {
            return Err(EvalError::PortSliceMismatch {
                kind: "output",
                expected: expected_out,
                actual: outputs.len(),
            });
        }

        // Phase 1: Load boundary inputs and current synchronous register outputs.
        for (i, (&inp, &iw)) in inputs.iter().zip(&compiled.input_widths).enumerate() {
            self.wires[i] = iw.normalize(inp);
        }
        for &(reg_idx, wire_idx) in &compiled.delay_reads {
            self.wires[wire_idx] = self.regs[reg_idx];
        }

        // Phase 2: Combinational topological pass.
        for &op in &compiled.comb_ops {
            match op {
                CombOp::Add {
                    lhs,
                    rhs,
                    out,
                    width,
                } => {
                    self.wires[out] = width.add(self.wires[lhs], self.wires[rhs]);
                }
                CombOp::Sub {
                    lhs,
                    rhs,
                    out,
                    width,
                } => {
                    self.wires[out] = width.sub(self.wires[lhs], self.wires[rhs]);
                }
                CombOp::Mul {
                    lhs,
                    rhs,
                    out,
                    width,
                } => {
                    self.wires[out] = width.mul(self.wires[lhs], self.wires[rhs]);
                }
                CombOp::Eqz { arg, out, width } => {
                    self.wires[out] = width.eqz(self.wires[arg]);
                }
                CombOp::Split {
                    arg,
                    out0,
                    out1,
                    width,
                } => {
                    let v = width.normalize(self.wires[arg]);
                    self.wires[out0] = v;
                    self.wires[out1] = v;
                }
                CombOp::Trunc {
                    arg,
                    out,
                    dst_width,
                }
                | CombOp::Ext {
                    arg,
                    out,
                    dst_width,
                } => {
                    self.wires[out] = dst_width.normalize(self.wires[arg]);
                }
            }
        }

        // Phase 3a: Emit boundary predictions.
        for (out_slot, &driver) in outputs.iter_mut().zip(&compiled.output_drivers) {
            *out_slot = driver.map_or(0, |wire_idx| self.wires[wire_idx]);
        }

        // Phase 3b: Synchronously latch all state registers in-place.
        for &(reg_idx, in_wire) in &compiled.delay_latches {
            self.regs[reg_idx] = self.wires[in_wire];
        }
        for chain in &compiled.shift_chains {
            for stage in (1..chain.hops).rev() {
                self.regs[chain.base_reg + stage] = self.regs[chain.base_reg + stage - 1];
            }
            self.regs[chain.base_reg] = self.wires[chain.src_wire];
        }

        Ok(())
    }
}

/// 64-lane bit-parallel execution state for $k = 1$ circuits (Charter §9).
///
/// Bit $b \in \{0, \dots, 63\}$ of each `u64` word represents an independent Boolean trajectory
/// of the same fixed [`CompiledCircuit`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BitParallel64State {
    regs: Vec<u64>,
    wires: Vec<u64>,
}

impl BitParallel64State {
    /// Allocates and initialises all 64 lanes to `compiled`'s declared register defaults.
    ///
    /// # Errors
    ///
    /// Returns [`EvalError::UnsupportedBitParallelHeterogeneous`] if `compiled` is heterogeneous, or
    /// [`EvalError::UnsupportedBitParallelWidth`] if `compiled.width().bits() != 1`.
    pub fn new(compiled: &CompiledCircuit) -> Result<Self, EvalError> {
        if compiled.is_heterogeneous {
            return Err(EvalError::UnsupportedBitParallelHeterogeneous);
        }
        if compiled.width.bits() != 1 {
            return Err(EvalError::UnsupportedBitParallelWidth {
                actual_bits: compiled.width.bits(),
            });
        }
        let regs = compiled
            .reg_inits
            .iter()
            .map(|r| if r.initial_value == 0 { 0u64 } else { u64::MAX })
            .collect();
        let wires = vec![0u64; compiled.num_wires];
        Ok(Self { regs, wires })
    }

    /// Resets all 64 lanes to `compiled`'s declared register defaults.
    pub fn reset(&mut self, compiled: &CompiledCircuit) {
        assert_eq!(self.regs.len(), compiled.reg_inits.len());
        for (slot, init) in self.regs.iter_mut().zip(&compiled.reg_inits) {
            *slot = if init.initial_value == 0 {
                0u64
            } else {
                u64::MAX
            };
        }
        self.wires.fill(0);
    }

    /// Read-only view of packed 64-lane register words.
    #[must_use]
    pub fn registers(&self) -> &[u64] {
        &self.regs
    }

    /// Sets packed 64-lane register words directly (bit $b$ = initial state of lane $b$).
    ///
    /// # Errors
    ///
    /// Returns [`EvalError::RegisterCountMismatch`] if `packed_regs.len() != total_registers()`.
    pub fn set_packed_registers(&mut self, packed_regs: &[u64]) -> Result<(), EvalError> {
        if packed_regs.len() != self.regs.len() {
            return Err(EvalError::RegisterCountMismatch {
                expected: self.regs.len(),
                actual: packed_regs.len(),
            });
        }
        self.regs.copy_from_slice(packed_regs);
        Ok(())
    }

    /// Advances all 64 independent Boolean trajectories simultaneously by one tick.
    ///
    /// # Errors
    ///
    /// Returns [`EvalError::PortSliceMismatch`] if `packed_inputs` or `packed_outputs` mismatch.
    pub fn step(
        &mut self,
        compiled: &CompiledCircuit,
        packed_inputs: &[u64],
        packed_outputs: &mut [u64],
    ) -> Result<(), EvalError> {
        let expected_in = usize::from(compiled.num_inputs);
        let expected_out = usize::from(compiled.num_outputs);
        if packed_inputs.len() != expected_in {
            return Err(EvalError::PortSliceMismatch {
                kind: "input",
                expected: expected_in,
                actual: packed_inputs.len(),
            });
        }
        if packed_outputs.len() != expected_out {
            return Err(EvalError::PortSliceMismatch {
                kind: "output",
                expected: expected_out,
                actual: packed_outputs.len(),
            });
        }

        // Phase 1: Load 64-lane packed inputs and synchronous registers.
        self.wires[..expected_in].copy_from_slice(packed_inputs);
        for &(reg_idx, wire_idx) in &compiled.delay_reads {
            self.wires[wire_idx] = self.regs[reg_idx];
        }

        // Phase 2: Bitwise parallel combinational pass over GF(2).
        for &op in &compiled.comb_ops {
            match op {
                CombOp::Add { lhs, rhs, out, .. } | CombOp::Sub { lhs, rhs, out, .. } => {
                    self.wires[out] = self.wires[lhs] ^ self.wires[rhs];
                }
                CombOp::Mul { lhs, rhs, out, .. } => {
                    self.wires[out] = self.wires[lhs] & self.wires[rhs];
                }
                CombOp::Eqz { arg, out, .. } => {
                    self.wires[out] = !self.wires[arg];
                }
                CombOp::Split {
                    arg, out0, out1, ..
                } => {
                    let v = self.wires[arg];
                    self.wires[out0] = v;
                    self.wires[out1] = v;
                }
                CombOp::Trunc { .. } | CombOp::Ext { .. } => {
                    unreachable!("BitParallel64State rejects heterogeneous circuits")
                }
            }
        }

        // Phase 3a: Emit packed 64-lane boundary predictions.
        for (out_slot, &driver) in packed_outputs.iter_mut().zip(&compiled.output_drivers) {
            *out_slot = driver.map_or(0u64, |wire_idx| self.wires[wire_idx]);
        }

        // Phase 3b: Synchronously latch all 64-lane registers.
        for &(reg_idx, in_wire) in &compiled.delay_latches {
            self.regs[reg_idx] = self.wires[in_wire];
        }
        for chain in &compiled.shift_chains {
            for stage in (1..chain.hops).rev() {
                self.regs[chain.base_reg + stage] = self.regs[chain.base_reg + stage - 1];
            }
            self.regs[chain.base_reg] = self.wires[chain.src_wire];
        }

        Ok(())
    }
}
