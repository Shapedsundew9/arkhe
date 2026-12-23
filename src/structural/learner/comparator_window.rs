//! Rolling Wake window of one mature comparator.

use std::collections::VecDeque;

use crate::substrate::NodeId;

#[derive(Clone, Debug)]
pub(super) struct ComparatorWakeWindow {
    pub(super) sub_node: NodeId,
    pub(super) capacity: usize,
    pub(super) disagree: VecDeque<bool>,
    pub(super) r_primary: VecDeque<f64>,
    pub(super) r_alt: VecDeque<f64>,
    pub(super) e_primary: VecDeque<bool>,
    pub(super) e_alt: VecDeque<bool>,
}

impl ComparatorWakeWindow {
    pub(super) fn new(sub_node: NodeId, capacity: usize) -> Self {
        Self {
            sub_node,
            capacity,
            disagree: VecDeque::with_capacity(capacity),
            r_primary: VecDeque::with_capacity(capacity),
            r_alt: VecDeque::with_capacity(capacity),
            e_primary: VecDeque::with_capacity(capacity),
            e_alt: VecDeque::with_capacity(capacity),
        }
    }

    pub(super) fn clear(&mut self) {
        self.disagree.clear();
        self.r_primary.clear();
        self.r_alt.clear();
        self.e_primary.clear();
        self.e_alt.clear();
    }

    pub(super) fn is_full(&self) -> bool {
        self.disagree.len() >= self.capacity
    }

    pub(super) fn push(
        &mut self,
        disagree: bool,
        r_primary: f64,
        r_alt: f64,
        e_primary: bool,
        e_alt: bool,
    ) {
        if self.capacity == 0 {
            return;
        }
        if self.disagree.len() >= self.capacity {
            self.disagree.pop_front();
            self.r_primary.pop_front();
            self.r_alt.pop_front();
            self.e_primary.pop_front();
            self.e_alt.pop_front();
        }
        self.disagree.push_back(disagree);
        self.r_primary.push_back(r_primary);
        self.r_alt.push_back(r_alt);
        self.e_primary.push_back(e_primary);
        self.e_alt.push_back(e_alt);
    }

    pub(super) fn swap_primary_alt(&mut self) {
        std::mem::swap(&mut self.r_primary, &mut self.r_alt);
        std::mem::swap(&mut self.e_primary, &mut self.e_alt);
    }

    pub(super) fn disagreement_count(&self) -> usize {
        self.disagree.iter().filter(|&&d| d).count()
    }

    pub(super) fn flux_primary(&self) -> f64 {
        self.r_primary.iter().sum()
    }

    pub(super) fn flux_alt(&self) -> f64 {
        self.r_alt.iter().sum()
    }

    pub(super) fn disagreement_count_tail(&self, w: usize) -> usize {
        let start = self.disagree.len().saturating_sub(w);
        self.disagree.iter().skip(start).filter(|&&d| d).count()
    }

    pub(super) fn e_primary_count_tail(&self, w: usize) -> usize {
        let start = self.e_primary.len().saturating_sub(w);
        self.e_primary.iter().skip(start).filter(|&&e| e).count()
    }

    pub(super) fn e_alt_count_tail(&self, w: usize) -> usize {
        let start = self.e_alt.len().saturating_sub(w);
        self.e_alt.iter().skip(start).filter(|&&e| e).count()
    }

    pub(super) fn flux_primary_tail(&self, w: usize) -> f64 {
        let start = self.r_primary.len().saturating_sub(w);
        self.r_primary.iter().skip(start).sum()
    }

    pub(super) fn flux_alt_tail(&self, w: usize) -> f64 {
        let start = self.r_alt.len().saturating_sub(w);
        self.r_alt.iter().skip(start).sum()
    }
}
