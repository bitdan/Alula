use super::{Call, Code, Failure, Hub, MAX_IN_FLIGHT, MutexGuard, PublicKey, Queued, State, Want};

const BURST: usize = 4;
const RESERVED: usize = 4;

impl Hub {
    pub(super) fn with_slot<'a, T>(
        &'a self,
        mut state: MutexGuard<'a, State>,
        key: &PublicKey,
        save: impl FnOnce() -> T,
    ) -> (MutexGuard<'a, State>, T) {
        state.preparing.push(*key);
        drop(state);
        let result = save();
        let mut state = self.state();
        let slot = state.preparing.iter().position(|k| k == key).unwrap();
        state.preparing.swap_remove(slot);
        (state, result)
    }
}

impl State {
    // Include dispatched requests and reservations held while the hub lock is released for I/O.
    pub(super) fn admit(&self, device: &PublicKey, call: &Call) -> Result<(), Failure> {
        let limit = if control(call) {
            MAX_IN_FLIGHT
        } else {
            MAX_IN_FLIGHT - RESERVED
        };
        let used = self
            .pending
            .values()
            .filter(|p| p.device == *device)
            .count()
            + self.preparing.iter().filter(|k| *k == device).count();
        if used >= limit {
            return Err(Failure::new(
                Code::NotPossible,
                "too many outstanding requests",
            ));
        }
        Ok(())
    }

    pub(super) fn dequeue(&mut self) -> Option<Queued> {
        // Promote the oldest mutation for the target session with its control.
        // A stop must never jump over the send it is intended to stop.
        if self.burst < BURST
            && let Some(target) = self
                .queue
                .iter()
                .filter_map(|q| self.pending.get(&q.key))
                .find(|p| control(&p.call))
            && let Some(index) = self.queue.iter().position(|q| {
                self.pending.get(&q.key).is_some_and(|p| {
                    matches!(p.want, Want::Recorded) && p.call.session() == target.call.session()
                })
            })
            && index > 0
        {
            self.burst += 1;
            return self.queue.remove(index);
        }
        self.burst = 0;
        self.queue.pop_front()
    }
}

fn control(call: &Call) -> bool {
    matches!(
        call,
        Call::Stop { .. } | Call::StopTask { .. } | Call::Answer { .. }
    )
}
