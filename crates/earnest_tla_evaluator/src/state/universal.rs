use super::{
    ActionControl, ActionEntry, ActionItem, ActionList, EXPANSION_LIMIT, Environment,
    EvaluationError, Evaluator, Junction, Node, Rc, RelationKind, States, Value,
    evaluate_predicate, push_item,
};
use crate::evaluate::Slot;

struct Branch<'program> {
    entry: Rc<ActionEntry<'program>>,
    depth: usize,
    deferred: Option<Rc<crate::evaluate::DeferredAction>>,
}

pub(crate) struct Pending<'program> {
    unbound: usize,
    stack: Vec<Branch<'program>>,
}

pub(super) fn unbound(slots: &[Option<Value>]) -> usize {
    slots.iter().filter(|slot| slot.is_none()).count()
}

pub(super) fn active(evaluator: &Evaluator<'_, '_>, slots: &[Option<Value>]) -> bool {
    evaluator
        .pending
        .as_ref()
        .is_some_and(|pending| pending.unbound == unbound(slots))
}

fn push<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    entry: Rc<ActionEntry<'program>>,
) -> Result<(), EvaluationError> {
    let mut pending = evaluator.pending.take().expect("active choice traversal");
    let result = evaluator.reserve_output(&mut pending.stack);
    if result.is_ok() {
        pending.stack.push(Branch {
            entry,
            depth: evaluator.override_depth,
            deferred: evaluator.deferred_action(),
        });
    }
    evaluator.pending = Some(pending);
    result
}

pub(super) fn defer<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    item: ActionItem<'program>,
    rest: &ActionList<'program>,
) -> Result<(), EvaluationError> {
    push(
        evaluator,
        Rc::new(ActionEntry {
            item,
            rest: rest.clone(),
        }),
    )
}

pub(super) fn drive<'program, 'cache>(
    evaluator: &mut Evaluator<'program, 'cache>,
    unbound: usize,
    entry: Rc<ActionEntry<'program>>,
    mut step: impl FnMut(
        &mut Evaluator<'program, 'cache>,
        ActionList<'program>,
    ) -> Result<ActionControl, EvaluationError>,
) -> Result<ActionControl, EvaluationError> {
    if evaluator
        .pending
        .as_ref()
        .is_some_and(|pending| pending.unbound == unbound)
    {
        push(evaluator, entry)?;
        return Ok(ActionControl::Continue);
    }
    if evaluator.universal_depth >= EXPANSION_LIMIT {
        return Err(EvaluationError::unsupported(
            "Deeply nested universal action".to_owned(),
        ));
    }
    let override_depth = evaluator.override_depth;
    let outer = evaluator.pending.replace(Pending {
        unbound,
        stack: vec![Branch {
            entry,
            depth: override_depth,
            deferred: evaluator.deferred_action(),
        }],
    });
    evaluator.universal_depth += 1;
    let result = (|| {
        while let Some(Branch {
            entry: current,
            depth,
            deferred,
        }) = evaluator
            .pending
            .as_mut()
            .and_then(|pending| pending.stack.pop())
        {
            evaluator.check_deadline()?;
            evaluator.override_depth = depth;
            evaluator.restore_action(deferred);
            let items = match &current.item {
                ActionItem::Choices(choices) => choices.expand(evaluator, &current.rest)?,
                _ => Some(current),
            };
            if step(evaluator, items)? == ActionControl::FoundWitness {
                return Ok(ActionControl::FoundWitness);
            }
        }
        Ok(ActionControl::Continue)
    })();
    evaluator.override_depth = override_depth;
    evaluator.universal_depth -= 1;
    evaluator.pending = outer;
    result
}

pub(super) struct Choices<'program> {
    body: &'program Node,
    environment: Environment<'program>,
    slots: Rc<[Slot]>,
    positions: Vec<usize>,
    junction: Junction,
    override_depth: usize,
}

impl<'program> Choices<'program> {
    pub(super) fn schedule(
        evaluator: &mut Evaluator<'program, '_>,
        junction: Junction,
        slots: Vec<Slot>,
        body: &'program Node,
        environment: &Environment<'program>,
        mut rest: ActionList<'program>,
    ) -> Result<ActionList<'program>, EvaluationError> {
        if let Some(positions) = Evaluator::first_position(&slots) {
            if junction == Junction::Conjunction {
                evaluator.validate_patterns(&slots)?;
            }
            push_item(
                &mut rest,
                ActionItem::Choices(Box::new(Self {
                    body,
                    environment: environment.clone(),
                    slots: slots.into(),
                    positions,
                    junction,
                    override_depth: evaluator.override_depth,
                })),
            );
        }
        Ok(rest)
    }

    fn expand(
        &self,
        evaluator: &mut Evaluator<'program, '_>,
        rest: &ActionList<'program>,
    ) -> Result<ActionList<'program>, EvaluationError> {
        evaluator.override_depth = self.override_depth;
        let environment =
            Evaluator::bind_position(&self.slots, &self.positions, &self.environment)?;
        let mut tail = rest.clone();
        if let Some(positions) = Evaluator::advance_position(&self.slots, self.positions.clone()) {
            let next = ActionItem::Choices(Box::new(Self {
                body: self.body,
                environment: self.environment.clone(),
                slots: Rc::clone(&self.slots),
                positions,
                junction: self.junction,
                override_depth: self.override_depth,
            }));
            match self.junction {
                Junction::Conjunction => push_item(&mut tail, next),
                Junction::Disjunction => defer(evaluator, next, rest)?,
            }
        }
        push_item(
            &mut tail,
            ActionItem::Predicate {
                node: self.body,
                environment,
            },
        );
        Ok(tail)
    }

    pub(super) fn test(
        &self,
        evaluator: &mut Evaluator<'program, '_>,
        states: States<'_>,
        relation: RelationKind,
    ) -> Result<ActionControl, EvaluationError> {
        let mut cursor = Some(self.positions.clone());
        while let Some(positions) = cursor {
            evaluator.check_deadline()?;
            let bound = Evaluator::bind_position(&self.slots, &positions, &self.environment)?;
            if evaluate_predicate(evaluator, self.body, &bound, states, relation)?
                == ActionControl::Continue
            {
                return Ok(ActionControl::Continue);
            }
            cursor = Evaluator::advance_position(&self.slots, positions);
        }
        Ok(ActionControl::FoundWitness)
    }
}
