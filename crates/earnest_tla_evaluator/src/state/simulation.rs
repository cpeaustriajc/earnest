use super::{
    ActionControl, ActionList, ActionState, Callee, DefinitionBody, Environment, EvaluationError,
    Evaluator, Junction, Node, NodeKind, OverrideStatus, States, run_action,
};
use crate::evaluate::Slot;
use crate::randomization::ActionChoice;

#[derive(Clone)]
struct Call<'program> {
    definition: usize,
    arguments: &'program [super::Argument],
    caller: Environment<'program>,
}

struct Group<'program> {
    first: usize,
    call: Option<Call<'program>>,
    branches: Vec<&'program Node>,
    slots: Vec<Slot>,
    environment: Environment<'program>,
}

fn alternatives(node: &Node) -> Vec<&Node> {
    let mut pending = vec![node];
    let mut branches = Vec::new();
    while let Some(current) = pending.pop() {
        match &current.kind {
            NodeKind::Or(left, right) => {
                pending.push(right);
                pending.push(left);
            }
            NodeKind::DisjunctionList(items) => pending.extend(items.iter().rev()),
            _ => branches.push(current),
        }
    }
    branches
}

fn splits(program: &super::Program, node: &Node, depth: usize) -> bool {
    if depth >= super::EXPANSION_LIMIT {
        return false;
    }
    match &node.kind {
        NodeKind::DisjunctionList(_)
        | NodeKind::Or(..)
        | NodeKind::Quantified {
            junction: Junction::Disjunction,
            ..
        } => true,
        NodeKind::Let { body, .. } => splits(program, body, depth + 1),
        NodeKind::Call {
            callee: Callee::Definition(index),
            ..
        } => {
            let (resolved, status) = program.resolve_definition_index(*index);
            status == OverrideStatus::Original
                && matches!(&program.definitions[resolved].body, DefinitionBody::Expression(body) if splits(program, body, depth + 1))
        }
        _ => false,
    }
}

fn too_large() -> EvaluationError {
    EvaluationError::unsupported(
        "Simulation action count exceeds platform index capacity".to_owned(),
    )
}

#[derive(Default)]
struct Actions<'program> {
    count: usize,
    call: Option<Call<'program>>,
    groups: Vec<Group<'program>>,
}

impl<'program> Actions<'program> {
    fn collect(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        node: &'program Node,
        environment: &Environment<'program>,
        depth: usize,
    ) -> Result<(), EvaluationError> {
        if depth >= super::EXPANSION_LIMIT {
            return Err(EvaluationError::unsupported(
                "Recursive or deeply nested simulation actions".to_owned(),
            ));
        }
        for branch in alternatives(node) {
            evaluator.check_deadline()?;
            match &branch.kind {
                NodeKind::Call {
                    callee: Callee::Definition(index),
                    arguments,
                } => {
                    let (resolved, status) = evaluator.program().resolve_definition_index(*index);
                    if status == OverrideStatus::Original
                        && let DefinitionBody::Expression(body) =
                            &evaluator.program().definitions[resolved].body
                        && splits(evaluator.program(), body, depth)
                        && super::constant_arguments(evaluator.program(), arguments, environment)
                    {
                        let scope =
                            Environment::with_substitutions(environment.substitutions.clone());
                        let scope = Evaluator::bind_arguments(arguments, environment, &scope)?;
                        let previous = self.call.replace(Call {
                            definition: resolved,
                            arguments,
                            caller: environment.clone(),
                        });
                        self.collect(evaluator, body, &scope, depth + 1)?;
                        self.call = previous;
                        continue;
                    }
                }
                NodeKind::Let { definitions, body } => {
                    let scope = Evaluator::let_environment(definitions, environment);
                    self.collect(evaluator, body, &scope, depth + 1)?;
                    continue;
                }
                NodeKind::Quantified {
                    junction: Junction::Disjunction,
                    bounds,
                    body,
                } if bounds.iter().all(|bound| {
                    super::constant_operand(evaluator.program(), &bound.set, environment)
                }) =>
                {
                    if let Ok(slots) = evaluator.slots(bounds, environment, States::empty()) {
                        let count = Evaluator::choice_count(&slots).ok_or_else(too_large)?;
                        if count > 0 {
                            let branches = alternatives(body);
                            if branches
                                .iter()
                                .any(|branch| splits(evaluator.program(), branch, depth))
                            {
                                for position in 0..count {
                                    evaluator.check_deadline()?;
                                    let values = Evaluator::choice_at(&slots, position);
                                    let bound =
                                        Evaluator::bind_choice(&slots, &values, environment)?;
                                    self.collect(evaluator, body, &bound, depth + 1)?;
                                }
                            } else {
                                self.push(evaluator, environment, slots, branches, count)?;
                            }
                            continue;
                        }
                    }
                }
                _ => {}
            }
            self.push(evaluator, environment, Vec::new(), vec![branch], 1)?;
        }
        Ok(())
    }

    fn push(
        &mut self,
        evaluator: &mut Evaluator<'program, '_>,
        environment: &Environment<'program>,
        slots: Vec<Slot>,
        branches: Vec<&'program Node>,
        count: usize,
    ) -> Result<(), EvaluationError> {
        if self.groups.len() >= 65_536 {
            return Err(EvaluationError::unsupported(
                "Simulation action expansion exceeds 65536 groups".to_owned(),
            ));
        }
        let size = count.checked_mul(branches.len()).ok_or_else(too_large)?;
        evaluator.reserve_output(&mut self.groups)?;
        self.groups.push(Group {
            first: self.count,
            call: self.call.clone(),
            slots,
            branches,
            environment: environment.clone(),
        });
        self.count = self.count.checked_add(size).ok_or_else(too_large)?;
        Ok(())
    }
}

pub(super) fn sample<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    rest: &ActionList<'program>,
    state: &mut ActionState<'program, '_, '_>,
    choice: ActionChoice,
) -> Result<ActionControl, EvaluationError> {
    let mut actions = Actions::default();
    actions.collect(evaluator, node, environment, 0)?;
    for index in choice.order(actions.count) {
        evaluator.check_deadline()?;
        let group =
            &actions.groups[actions.groups.partition_point(|group| group.first <= index) - 1];
        let offset = index - group.first;
        let branch = group.branches[offset % group.branches.len()];
        let values = Evaluator::choice_at(&group.slots, offset / group.branches.len());
        let bound = Evaluator::bind_choice(&group.slots, &values, &group.environment)?;
        let result = if evaluator.simulation_trace() {
            let (definition, arguments) = if let Some(call) = &group.call {
                (
                    Some(call.definition),
                    super::action_arguments(evaluator, call.arguments, &call.caller)
                        .unwrap_or_default(),
                )
            } else if let Some(super::IncomingAction::Named {
                definition,
                arguments,
            }) = state.incoming.as_deref()
            {
                (Some(*definition), arguments.clone())
            } else {
                (None, Vec::new())
            };
            let incoming =
                super::IncomingAction::branch(evaluator.program(), branch, definition, arguments);
            let saved = evaluator.enter_action(incoming.as_deref())?;
            let previous = std::mem::replace(&mut state.incoming, incoming);
            let result = run_action(evaluator, branch, bound, rest.clone(), state);
            state.incoming = previous;
            evaluator.leave_action(saved);
            result
        } else {
            run_action(evaluator, branch, bound, rest.clone(), state)
        };
        result.map_err(|mut error| {
            if let super::ErrorKind::IncompleteSuccessor { action, multiple } = &mut error.kind {
                *multiple |= actions.count > 1;
                if let Some(call) = &group.call {
                    action.get_or_insert(call.definition);
                }
            }
            error
        })?;
        if state.output.has_successor() {
            break;
        }
    }
    Ok(ActionControl::Continue)
}
