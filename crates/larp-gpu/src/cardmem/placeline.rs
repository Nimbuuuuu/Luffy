//! Revisit large read-only shadows that fell back to system memory
//! under the VRAM placement line or the shadow pools' caps.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use crate::askwhy::Who;
use crate::shadow::Shadow;

const PER_FRAME: u64 = 64 << 20;
const UNTRACKED: u64 = 0;
const SPILLED: u64 = 1;
const INELIGIBLE: u64 = u64::MAX;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::enabled_by_default("LARP_PLACE_MOVE"))
}

pub(crate) struct Mark {
    state: AtomicU64,
    cooldown_until: AtomicU64,
}

impl Mark {
    pub(crate) const fn new() -> Self {
        Self {
            state: AtomicU64::new(UNTRACKED),
            cooldown_until: AtomicU64::new(0),
        }
    }

    pub(crate) fn spilled(&mut self) {
        if enabled() {
            *self.state.get_mut() = SPILLED;
            *self.cooldown_until.get_mut() = 0;
        }
    }

    pub(crate) fn spilled_until(&mut self, frame: u64) {
        if enabled() {
            *self.state.get_mut() = SPILLED;
            *self.cooldown_until.get_mut() = frame;
        }
    }

    pub(crate) fn asked(&self, who: Who) {
        let state = self.state.load(Relaxed);
        if state == UNTRACKED || state == INELIGIBLE
            || matches!(who, Who::CopySource | Who::CopyDest | Who::Fill | Who::RtRange)
        {
            return;
        }
        let now = crate::frame::current() + 2;
        if state < now {
            // A recording thread may declare a write while another is
            // recording a read. INELIGIBLE must remain terminal.
            self.state.fetch_max(now, Relaxed);
        }
    }

    pub(crate) fn wrote(&self) {
        if self.state.load(Relaxed) != UNTRACKED {
            self.state.store(INELIGIBLE, Relaxed);
        }
    }

    pub(crate) fn promoted(&self) {
        self.state.store(INELIGIBLE, Relaxed);
    }

    fn eligible(&self) -> bool {
        !matches!(self.state.load(Relaxed), UNTRACKED | INELIGIBLE)
    }

    pub(crate) fn recent(&self, frame: u64) -> bool {
        let state = self.state.load(Relaxed);
        let ready_at = self.cooldown_until.load(Relaxed);
        state > SPILLED && state != INELIGIBLE && state >= frame + 1 && frame >= ready_at
    }
}

static SPILLS: Mutex<Vec<Weak<Shadow>>> = Mutex::new(Vec::new());

/// Called after a shadow is stored, with neither shadow table locked.
pub(crate) fn note(copy: &Arc<Shadow>) {
    // A recording thread may already have bound the copy after the table
    // was unlocked. Its frame stamp still identifies an eligible spill.
    if copy.place.eligible() {
        SPILLS.lock().unwrap_or_else(|e| e.into_inner()).push(Arc::downgrade(copy));
    }
}

fn allow_promotions(demoted_bytes: u64, figures: Option<super::Figures>, pressure_level: u32) -> bool {
    if demoted_bytes > 0 || pressure_level > 0 {
        return false;
    }
    !figures.is_some_and(|f| f.used >= f.target() || f.over_budget())
}

/// Called under the submission lock before planning any new flight.
pub(crate) fn mover() {
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let frame = crate::frame::current();
    if LAST.swap(frame, Relaxed) == frame {
        return;
    }

    // Reclaim cold carded copies under VRAM pressure before considering promotions.
    let demoted = crate::shadow::demote_cold_cards(frame);
    if !enabled() || !allow_promotions(demoted, super::figures(), super::pressure_level()) {
        return;
    }

    let candidates: Vec<_> = {
        let mut spills = SPILLS.lock().unwrap_or_else(|e| e.into_inner());
        let mut candidates = Vec::new();
        spills.retain(|weak| {
            let Some(copy) = weak.upgrade() else { return false };
            if copy.place.recent(frame) {
                candidates.push(copy);
                true
            } else {
                copy.place.eligible()
            }
        });
        candidates
    };
    if candidates.is_empty() {
        return;
    }

    let mut room = super::placement_room().min(PER_FRAME);
    let mut moved = 0;
    for copy in candidates {
        if room == 0 {
            break;
        }
        let (start, len) = copy.span();
        let bytes = len.next_multiple_of(1 << 16);
        if bytes > room
            || crate::host::flights_write(start as usize, (start + len) as usize)
            || copy.writes_pending()
        {
            continue;
        }
        if crate::shadow::place_move(&copy, bytes, frame) {
            room -= bytes;
            moved += bytes;
        }
    }
    if moved != 0 {
        tracing::debug!(frame, mib = (moved as f64) / ((1 << 20) as f64), "card memory: promoted read-only shadows");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recent_read_only_bindings_are_candidates() {
        let frame = crate::frame::current();
        let mut mark = Mark::new();
        mark.state = AtomicU64::new(SPILLED);
        mark.asked(Who::CopySource);
        assert!(!mark.recent(frame));
        mark.asked(Who::Vertex);
        assert!(mark.eligible());
        assert!(mark.recent(frame));
        assert!(mark.recent(frame + 1));
        assert!(!mark.recent(frame + 2));
        mark.spilled_until(frame + 1);
        mark.asked(Who::Vertex);
        assert!(!mark.recent(frame), "demotion cooldown blocks immediate repromotion");
        assert!(mark.recent(frame + 1), "eligible once cooldown elapses");
        mark.wrote();
        mark.asked(Who::Index);
        assert!(!mark.recent(frame));
        assert!(!mark.eligible());
    }

    #[test]
    fn promotions_pause_under_demotion_pressure_or_target_exceeded() {
        let over_target = Some(super::super::Figures { budget: 7100 << 20, system: 7100 << 20, used: 7000 << 20 });
        let roomy = Some(super::super::Figures { budget: 7100 << 20, system: 7100 << 20, used: 4000 << 20 });
        assert!(!allow_promotions(64 << 20, roomy, 0));
        assert!(!allow_promotions(0, roomy, 1));
        assert!(!allow_promotions(0, over_target, 0));
        assert!(allow_promotions(0, roomy, 0));
    }
}
