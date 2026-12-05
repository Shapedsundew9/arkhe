use super::*;

/// Binary linear operator combining two delayed driver channels modulo $2^k$ in [`GeneratorConfig::T2_CrossLinear`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrossLinearOp {
    /// $A_0(t - d_0) + A_1(t - d_1) \bmod 2^k$.
    Add,
    /// $A_0(t - d_0) - A_1(t - d_1) \bmod 2^k$.
    Sub,
}

/// Nonlinear outer-totalistic gating operator for [`SpatialCaRule::OuterTotalisticGated`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CaGateOp {
    /// `(w_left * L + w_right * R) + Eqz(C) + add_const (mod 2^k)`.
    AddEqzCenter,
    /// `(w_left * L + w_right * R) * Eqz(C) + add_const (mod 2^k)`.
    MulEqzCenter,
    /// `C * Eqz(w_left * L + w_right * R) + add_const (mod 2^k)`.
    MulEqzSum,
    /// `(w_left * L + w_right * R) * C + add_const (mod 2^k)`.
    MulCenter,
}

/// Local neighbourhood update rule for [`GeneratorConfig::T3a_SpatialCA`] with periodic wrap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum SpatialCaRule {
    /// Elementary 1D cellular automaton rule ($0..=255$) over $k = 1$ (`(L << 2) | (C << 1) | R`).
    Elementary { rule: u8 },
    /// $\mathbb{Z}_{2^k}$ weighted neighbourhood sum `w_left * L + w_center * C + w_right * R + add_const`.
    NeighbourhoodAffine {
        w_left: u64,
        w_center: u64,
        w_right: u64,
        #[serde(default)]
        add_const: u64,
    },
    /// $\mathbb{Z}_{2^k}$ neighbourhood sum combined with nonlinear `EQZ`/`MUL` outer-totalistic gating.
    OuterTotalisticGated {
        w_left: u64,
        w_right: u64,
        gate: CaGateOp,
        #[serde(default)]
        add_const: u64,
    },
}

impl SpatialCaRule {
    /// Normalizes rule constants modulo $2^k$.
    #[must_use]
    pub const fn normalized(self, width: Width) -> Self {
        match self {
            Self::Elementary { rule } => Self::Elementary { rule },
            Self::NeighbourhoodAffine {
                w_left,
                w_center,
                w_right,
                add_const,
            } => Self::NeighbourhoodAffine {
                w_left: width.normalize(w_left),
                w_center: width.normalize(w_center),
                w_right: width.normalize(w_right),
                add_const: width.normalize(add_const),
            },
            Self::OuterTotalisticGated {
                w_left,
                w_right,
                gate,
                add_const,
            } => Self::OuterTotalisticGated {
                w_left: width.normalize(w_left),
                w_right: width.normalize(w_right),
                gate,
                add_const: width.normalize(add_const),
            },
        }
    }

    /// Evaluates one cell update from periodic neighbourhood `(left, center, right)`.
    #[must_use]
    pub const fn eval(self, width: Width, left: u64, center: u64, right: u64) -> u64 {
        match self {
            Self::Elementary { rule } => {
                let idx = ((left & 1) << 2) | ((center & 1) << 1) | (right & 1);
                ((rule >> idx) & 1) as u64
            }
            Self::NeighbourhoodAffine {
                w_left,
                w_center,
                w_right,
                add_const,
            } => {
                let s0 = width.mul(w_left, left);
                let s1 = width.mul(w_center, center);
                let s2 = width.mul(w_right, right);
                width.add(width.add(width.add(s0, s1), s2), add_const)
            }
            Self::OuterTotalisticGated {
                w_left,
                w_right,
                gate,
                add_const,
            } => {
                let sum_lr = width.add(width.mul(w_left, left), width.mul(w_right, right));
                let core = match gate {
                    CaGateOp::AddEqzCenter => width.add(sum_lr, width.eqz(center)),
                    CaGateOp::MulEqzCenter => width.mul(sum_lr, width.eqz(center)),
                    CaGateOp::MulEqzSum => width.mul(center, width.eqz(sum_lr)),
                    CaGateOp::MulCenter => width.mul(sum_lr, center),
                };
                width.add(core, add_const)
            }
        }
    }
}

/// Binary nonlinear operator combining two delayed driver channels modulo $2^k$ in [`GeneratorConfig::T2_CrossNonlinear`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrossNonlinearOp {
    /// $A_0(t - d_0) \cdot A_1(t - d_1) \bmod 2^k$.
    Mul,
    /// $A_0(t - d_0) \cdot \mathrm{Eqz}(A_1(t - d_1)) \bmod 2^k$.
    MulEqz,
    /// $A_0(t - d_0) + \mathrm{Eqz}(A_1(t - d_1)) \bmod 2^k$.
    AddEqz,
    /// $\mathrm{Eqz}(A_0(t - d_0)) \cdot \mathrm{Eqz}(A_1(t - d_1)) \bmod 2^k$.
    MulEqzPair,
}
