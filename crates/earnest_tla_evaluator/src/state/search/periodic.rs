use super::{Config, Duration, EvaluationFailure, Instant, SpecificationEvaluator, predicate};
use crate::state::States;

pub(super) const INTERVAL: Duration = Duration::from_secs(60);

pub(super) struct Periodic {
    pub(super) name: String,
    next: Instant,
}

impl Periodic {
    pub(super) fn start(configuration: &Config, delay: Duration) -> Option<Self> {
        Some(Self {
            name: configuration.periodic.clone()?,
            next: Instant::now() + delay,
        })
    }

    pub(super) fn due(&self) -> bool {
        Instant::now() >= self.next
    }

    pub(super) fn evaluate(
        &mut self,
        engine: &mut SpecificationEvaluator,
    ) -> Result<bool, EvaluationFailure> {
        let level = std::mem::replace(&mut engine.runtime.level, 1);
        let result = engine.evaluate_operator(&self.name, States::empty());
        engine.runtime.level = level;
        self.next = Instant::now() + INTERVAL;
        predicate(&self.name, &result?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use earnest_tla_syntax::{parse_config, read};

    #[test]
    fn periodic_checks_have_a_separate_level_and_rearm_after_evaluation() {
        let source = include_str!("../../../../../tasks/tla/regressions/RuntimeHooks.tla");
        let specification = read(source, &|_| None).unwrap();
        let configuration = parse_config("INIT Init NEXT Next _PERIODIC Tick").unwrap();
        let mut engine = SpecificationEvaluator::new(&specification, &configuration).unwrap();
        engine.runtime.level = 71;
        let mut periodic = Periodic::start(&configuration, Duration::ZERO).unwrap();
        assert!(periodic.due());
        assert!(!periodic.evaluate(&mut engine).unwrap());
        assert_eq!(engine.runtime.level, 71);
        assert_eq!(engine.take_printed(), [r#"<<"PERIODIC", 1>>"#]);
        assert!(!periodic.due());
    }
}
