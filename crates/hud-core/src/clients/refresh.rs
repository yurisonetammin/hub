use std::collections::HashSet;
use std::sync::Mutex;

static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

pub fn begin(vendor: &str) -> bool {
    let mut guard = RUNNING.lock().expect("refresh gate");
    let set = guard.get_or_insert_with(HashSet::new);
    set.insert(vendor.to_string())
}

pub fn finish(vendor: &str) {
    if let Ok(mut guard) = RUNNING.lock() {
        if let Some(set) = guard.as_mut() {
            set.remove(vendor);
        }
    }
}

pub fn is_running(vendor: &str) -> bool {
    RUNNING
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|set| set.contains(vendor)))
        .unwrap_or(false)
}
