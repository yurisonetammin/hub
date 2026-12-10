use super::discover::HostFacts;

pub fn collect() -> HostFacts {
    HostFacts { probed: false, ..HostFacts::default() }
}

pub fn forget() {}

/// Nothing to wait for off Windows: the same answer, at once.
pub fn cached() -> HostFacts {
    collect()
}
