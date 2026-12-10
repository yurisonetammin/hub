use std::sync::{Arc, OnceLock};
use tokio::sync::Notify;

use super::events::Bus;

#[derive(Clone)]
pub struct Hooks {
    pub notify: Arc<Notify>,
    pub bus: Arc<Bus>,
}

#[derive(Clone)]
pub struct Handle(pub Arc<Hooks>);

impl Handle {
    pub fn new() -> Self {
        Self(Arc::new(Hooks { notify: Arc::new(Notify::new()), bus: Arc::new(Bus::default()) }))
    }

    #[allow(dead_code)]
    pub fn wake(&self) {
        self.0.notify.notify_one();
    }
}

pub type HookSlot = Arc<OnceLock<Arc<Hooks>>>;

pub fn slot() -> HookSlot {
    Arc::new(OnceLock::new())
}
