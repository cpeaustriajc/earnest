use std::cell::Cell;
use std::rc::Rc;

pub(crate) const INCOMPLETE: &str = "Incomplete: process address space limit reached";

#[derive(Clone, Debug, Default)]
pub(crate) struct MemoryLimit(Option<Rc<AddressSpace>>);

#[derive(Debug)]
struct AddressSpace {
    threshold: usize,
    remaining: Cell<usize>,
    exhausted: Cell<bool>,
}

impl MemoryLimit {
    pub(crate) fn detect() -> Self {
        if cfg!(target_os = "linux")
            && let Ok(limits) = std::fs::read_to_string("/proc/self/limits")
            && let Some(bytes) = address_space_limit(&limits)
        {
            return Self(Some(Rc::new(AddressSpace {
                threshold: bytes - bytes / 16,
                remaining: Cell::new(0),
                exhausted: Cell::new(false),
            })));
        }
        Self::default()
    }

    pub(crate) fn exhausted(&self) -> bool {
        let Some(space) = &self.0 else { return false };
        if space.exhausted.get() {
            return true;
        }
        if let Some(remaining) = space.remaining.get().checked_sub(1) {
            space.remaining.set(remaining);
            return false;
        }
        space.remaining.set(255);
        if let Ok(status) = std::fs::read_to_string("/proc/self/status")
            && let Some(bytes) = virtual_size(&status)
            && bytes >= space.threshold
        {
            space.exhausted.set(true);
            return true;
        }
        false
    }

    pub(crate) fn grow<T>(&self, values: &mut Vec<T>) -> Result<(), crate::error::EvaluationError> {
        if self.exhausted() || !self.reserve(values) {
            return Err(crate::error::EvaluationError::evaluation(
                INCOMPLETE.to_owned(),
            ));
        }
        Ok(())
    }

    pub(crate) fn reserve<T>(&self, values: &mut Vec<T>) -> bool {
        if let Some(space) = &self.0
            && values.len() == values.capacity()
            && values.try_reserve(1).is_err()
        {
            space.exhausted.set(true);
            return false;
        }
        true
    }
}

fn address_space_limit(limits: &str) -> Option<usize> {
    limits
        .lines()
        .find_map(|line| line.strip_prefix("Max address space"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

fn virtual_size(status: &str) -> Option<usize> {
    let mut fields = status
        .lines()
        .find_map(|line| line.strip_prefix("VmSize:"))?
        .split_whitespace();
    let size = fields.next()?.parse::<usize>().ok()?;
    if fields.next()? != "kB" {
        return None;
    }
    size.checked_mul(1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_the_soft_address_limit_and_virtual_size() {
        assert_eq!(
            address_space_limit("Max address space    unlimited  unlimited bytes"),
            None
        );
        assert_eq!(
            address_space_limit("Max stack size 10 20 bytes\nMax address space 4096 8192 bytes"),
            Some(4096)
        );
        assert_eq!(
            virtual_size("VmPeak: 512 kB\nVmSize:\t256 kB\nVmRSS: 123 kB"),
            Some(262_144)
        );
        assert_eq!(virtual_size("VmSize: 1 pages"), None);
    }
}
