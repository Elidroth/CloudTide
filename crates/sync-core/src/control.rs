use std::sync::Arc;
use tokio::sync::watch;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunState {
    Running,
    Paused,
    /// Terminal for this run: transfers save their position and return.
    Stopped,
}

/// Handle the UI holds. Cheap to clone; every clone controls the same run.
#[derive(Clone)]
pub struct SyncControl {
    tx: Arc<watch::Sender<RunState>>,
}

impl Default for SyncControl {
    fn default() -> Self {
        Self::new()
    }
}

impl SyncControl {
    pub fn new() -> Self {
        Self { tx: Arc::new(watch::channel(RunState::Running).0) }
    }

    pub fn pause(&self) {
        self.set_from(RunState::Running, RunState::Paused);
    }

    pub fn resume(&self) {
        self.set_from(RunState::Paused, RunState::Running);
    }

    pub fn stop(&self) {
        self.tx.send_replace(RunState::Stopped);
    }

    pub fn state(&self) -> RunState {
        *self.tx.borrow()
    }

    /// One gate per worker task.
    pub fn gate(&self) -> Gate {
        Gate { rx: self.tx.subscribe() }
    }

    fn set_from(&self, from: RunState, to: RunState) {
        self.tx.send_if_modified(|s| {
            let hit = *s == from;
            if hit {
                *s = to;
            }
            hit
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

pub struct Gate {
    rx: watch::Receiver<RunState>,
}

impl Gate {
    /// Call between chunks: returns at once when running, waits while
    /// paused, and returns `Err(Stopped)` once stopped.
    pub async fn checkpoint(&mut self) -> Result<(), Stopped> {
        let state = self
            .rx
            .wait_for(|s| *s != RunState::Paused)
            .await
            .map(|s| *s)
            .unwrap_or(RunState::Stopped); // control dropped: treat as stop
        match state {
            RunState::Running => Ok(()),
            _ => Err(Stopped),
        }
    }

    /// Resolves as soon as the run is no longer `Running`. Race the
    /// in-flight chunk against this to drop it immediately on pause/stop.
    pub async fn interrupted(&mut self) {
        let _ = self.rx.wait_for(|s| *s != RunState::Running).await;
    }
}
