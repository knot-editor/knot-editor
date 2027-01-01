//! Controls through which tests drive and observe notice popups.

use super::*;

impl NoticePopups {
    pub(in crate::app::product) fn shown(&self) -> Vec<u64> {
        self.cards
            .iter()
            .filter(|card| !card.leaving)
            .map(|card| card.notice.id)
            .collect()
    }

    pub(in crate::app::product) fn painted(&self) -> usize {
        self.cards.len()
    }

    /// The fraction of a popup's timeout still to run, if it dismisses itself.
    pub(in crate::app::product) fn remaining(&self, id: u64, now: Instant) -> Option<f32> {
        self.countdowns.get(&id).map(|countdown| {
            (1. - countdown.elapsed(now).as_secs_f32() / self.timeout.as_secs_f32()).max(0.)
        })
    }

    pub(in crate::app::product) fn more(&self) -> usize {
        self.more
    }
}
