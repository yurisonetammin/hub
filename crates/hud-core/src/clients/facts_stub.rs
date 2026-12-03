use super::discover::HostFacts;

pub fn collect() -> HostFacts {
    HostFacts { probed: false, ..HostFacts::default() }
}
