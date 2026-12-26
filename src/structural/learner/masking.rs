//! Intervention masking on the Wake path (DR #69.6, #69.8).

use super::*;

impl ArkheLearner {
    /// Read-only growth guard of the lock law (DR #69.2): `(criterion met, buffered ticks)`. Below
    /// `window` buffered ticks the criterion is not computed and is `false`.
    #[must_use]
    pub fn lock_growth_guard(&self, port: u16, window: usize) -> (bool, usize) {
        let diag = &self.port_states[usize::from(port)].diagnostic_buffer;
        let (editable, obs_window) = (&self.editable, &self.obs_window);
        crate::structural::interventions::growth_guard(
            diag,
            editable,
            obs_window,
            self.growth_config,
            port,
            window,
        )
    }

    /// Declares the ports whose channel is overridden on the next observed tick (DR #69.8): no
    /// reward, null-model update or comparator score. Cleared by that observation.
    pub fn mask_intervened_ports(&mut self, masked_ports: u64) {
        self.editable.economy_mut().set_masked_ports(masked_ports);
    }

    /// Applies the pending mask to the tick just pushed to `obs_window`: clears the masked ports'
    /// diagnostics, holds the `FactBuffer`, and counts suspended ports.
    pub(super) fn apply_intervention_mask(&mut self) {
        let masked = self.editable.economy().masked_ports();
        if masked != 0 {
            // Tap `tau` at tick `u` reads frame `u - 1 - tau`, so ticks `t..=t + L + 1` can read `t`.
            let lag = u64::from(self.growth_config.deepening_max_lag);
            self.fact_buffer.hold(lag + 2);
        }
        let tick = self.newest_obs_tick();
        let oldest = self.obs_window.start_tick();
        for (p, state) in self.port_states.iter_mut().enumerate() {
            if p < 64 && (masked >> p) & 1 == 1 {
                state.masked_obs_tick = Some(tick);
                state.diagnostic_buffer.clear();
            }
            if state.masked_obs_tick.is_some_and(|t| t >= oldest) {
                state.growth_telemetry.masked_port_growth_suspended_ticks += 1;
            }
        }
    }

    fn newest_obs_tick(&self) -> u64 {
        (self.obs_window.start_tick() + self.obs_window.len() as u64).saturating_sub(1)
    }

    /// Whether `port`'s channel is overridden on the newest observed tick.
    pub(super) fn port_masked_now(&self, port: usize) -> bool {
        self.port_states[port].masked_obs_tick == Some(self.newest_obs_tick())
    }

    /// Whether `obs_window` holds a tick on which `port`'s channel was overridden. Ring and replay
    /// code read the whole window, so the port does not grow until that tick leaves it. It also
    /// waits while a counterexample of the port is incomplete (DR #69.6).
    pub(super) fn port_growth_suspended(&self, port: usize) -> bool {
        self.port_states[port]
            .masked_obs_tick
            .is_some_and(|t| t >= self.obs_window.start_tick())
            || self.port_growth_pending(port as u16)
    }

    /// Stores one observed Wake tick in the passive [`FactBuffer`].
    pub(super) fn record_wake_fact(
        &mut self,
        predictions: &[u64],
        truth: &[u64],
        pre_epoch: u64,
        pre_registers: &[u64],
    ) {
        let mut consistent_channel_mask = 0u64;
        for (c, (&p_val, &o_val)) in predictions.iter().zip(truth.iter()).enumerate() {
            let port_w = self.editable.circuit().output_width(c as u16);
            if c < 64 && port_w.normalize(p_val) == port_w.normalize(o_val) {
                consistent_channel_mask |= 1u64 << c;
            }
        }
        if self.fact_buffer.push_frame_with_state_and_consistency(
            truth,
            pre_epoch,
            pre_registers,
            consistent_channel_mask,
        ) {
            self.sleep_telemetry.fact_buffer_evictions =
                self.sleep_telemetry.fact_buffer_evictions.saturating_add(1);
        }
        self.sleep_telemetry.fact_buffer_held_ticks = self.fact_buffer.held_ticks();
        self.sleep_telemetry.fact_buffer_restarts = self.fact_buffer.restarts();
    }
}

#[cfg(test)]
#[path = "guard_tests.rs"]
mod guard_tests;
