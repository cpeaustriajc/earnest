use super::{
    EvaluationFailure, Evaluator, SpecificationEvaluator, failure_from_evaluation_error, temporal,
    unsupported,
};
use crate::evaluate::{Binding, Environment, Lazy, Slot, States, bind};
use crate::program::{BoundNode, Callee, InstanceTarget, Junction, Node, NodeKind, Program};
use crate::state::{EXPANSION_LIMIT, contains_temporal_split, resolve_configuration_definition};
use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::Value;
use std::cell::OnceCell;
use std::rc::Rc;

pub(super) const EXPANSION_BUDGET: usize = 4096;

#[derive(Default)]
pub(super) struct Properties {
    requires_extension: bool,
    pub(super) invariants: Vec<Property>,
    pub(super) initial: Vec<Property>,
    pub(super) actions: Vec<Property>,
    pub(super) temporal: Vec<Property>,
}

#[derive(Clone)]
pub(super) struct Property {
    pub(super) name: String,
    root: usize,
    steps: Vec<Step>,
}

#[derive(Clone)]
enum Step {
    Choice(Rc<[Slot]>, Rc<[Value]>),
    Singleton(Rc<Singleton>),
    Expand,
    Conjunct(usize),
    Unbox,
    Conclusion,
}

#[derive(Clone, Copy)]
pub(super) enum Cache {
    Shared,
    Isolated,
}

impl Property {
    fn descend(&self, step: Step) -> Self {
        let mut child = self.clone();
        child.steps.push(step);
        child
    }

    fn named(mut self, program: &Program, node: &Node) -> Self {
        if let NodeKind::Call {
            callee: Callee::Definition(target),
            ..
        }
        | NodeKind::Instance {
            target:
                InstanceTarget::Call {
                    callee: Callee::Definition(target),
                    ..
                },
            ..
        } = &node.kind
        {
            self.name.clone_from(&program.definitions[*target].name);
        } else if matches!(
            node.kind,
            NodeKind::Call {
                callee: Callee::Local(_),
                ..
            }
        ) && let Some(name) = program.local_calls.get(&(node.module, node.place))
        {
            self.name.clone_from(name);
        }
        self
    }

    fn invariant(&self, program: &Program, specification: &Specification, inner: &Node) -> Self {
        let mut predicate = self.descend(Step::Unbox);
        if let NodeKind::Call {
            callee: Callee::Definition(target),
            arguments,
        } = &inner.kind
            && arguments.is_empty()
            && specification.operator_level(&program.definitions[*target].name) == Some(1)
        {
            predicate
                .name
                .clone_from(&program.definitions[*target].name);
        }
        predicate
    }

    pub(super) fn resolve<'program>(
        &self,
        program: &'program Program,
    ) -> Result<(&'program Node, Environment<'program>), EvaluationFailure> {
        self.resolve_with_cache(program, Cache::Shared)
    }

    pub(super) fn resolve_with_cache<'program>(
        &self,
        program: &'program Program,
        cache: Cache,
    ) -> Result<(&'program Node, Environment<'program>), EvaluationFailure> {
        let mut node = program
            .property_body(self.root)
            .ok_or_else(|| unsupported(format!("Expected a formula for {}", self.name)))?;
        let mut environment = Environment::empty();
        for step in &self.steps {
            match (step, &node.kind) {
                (Step::Expand, NodeKind::Let { definitions, body }) => {
                    environment = Evaluator::let_environment(definitions, &environment);
                    node = body;
                }
                (Step::Expand, _) => {
                    (node, environment) = temporal::definition(program, node, &environment)?;
                }
                (Step::Conjunct(index), NodeKind::And(left, right)) => {
                    node = if *index == 0 { left } else { right }
                }
                (Step::Conjunct(index), NodeKind::ConjunctionList(items)) => node = &items[*index],
                (Step::Singleton(single), NodeKind::Quantified { bounds, body, .. }) => {
                    let (value, scope) = singleton(
                        &bounds[0].set,
                        &environment,
                        single.choice.as_ref(),
                        &mut single.constants.iter().map(|cell| match cache {
                            Cache::Shared => Rc::clone(cell),
                            Cache::Isolated => Rc::new((**cell).clone()),
                        }),
                    )?;
                    environment = bind(
                        &environment,
                        Binding::Lazy(Rc::new(Lazy {
                            node: value,
                            environment: scope,
                            value: std::cell::OnceCell::new(),
                        })),
                    );
                    node = body;
                }
                (Step::Choice(slots, values), NodeKind::Quantified { body, .. }) => {
                    environment = Evaluator::bind_choice(slots, values, &environment)
                        .map_err(|error| failure_from_evaluation_error(&error))?;
                    node = body;
                }
                (Step::Conclusion, NodeKind::Implies(_, right)) => node = right,
                (Step::Unbox, NodeKind::Always(inner)) => node = inner,
                _ => unreachable!("property path follows the immutable program"),
            }
        }
        Ok((node, environment))
    }

    pub(super) fn evaluate(
        &self,
        engine: &mut SpecificationEvaluator,
        states: States<'_>,
    ) -> Result<Value, EvaluationFailure> {
        let (node, environment) = self.resolve(&engine.program)?;
        Evaluator::new(
            &engine.program,
            &mut engine.table,
            &mut engine.printed,
            &mut engine.definition_values,
            &mut engine.runtime,
        )
        .evaluate(node, &environment, states)
        .map_err(|error| failure_from_evaluation_error(&error))
    }
}

struct Singleton {
    choice: Option<Choice>,
    constants: Vec<Rc<OnceCell<Value>>>,
}

struct Choice {
    slots: Vec<Slot>,
    values: Vec<Value>,
}

fn singleton<'program>(
    set: &'program Node,
    environment: &Environment<'program>,
    choice: Option<&Choice>,
    constants: &mut impl Iterator<Item = Rc<OnceCell<Value>>>,
) -> Result<(&'program Node, Environment<'program>), EvaluationFailure> {
    let (mut node, mut scope) = match (&set.kind, choice) {
        (NodeKind::SetOf(items), None) => (&items[0], environment.clone()),
        (NodeKind::Image { body, .. }, Some(choice)) => {
            let scope = Evaluator::bind_choice(&choice.slots, &choice.values, environment)
                .map_err(|error| failure_from_evaluation_error(&error))?;
            (body.as_ref(), scope)
        }
        _ => unreachable!("singleton follows a constant set expression"),
    };
    while let NodeKind::Let { definitions, body } = &node.kind {
        scope = Evaluator::let_with_constants(definitions, &scope, constants);
        node = body;
    }
    Ok((node, scope))
}

fn deferred_singleton<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    bounds: &'program [BoundNode],
    environment: &Environment<'program>,
) -> Result<Option<Step>, EvaluationFailure> {
    let [bound] = bounds else { return Ok(None) };
    if bound.tuple
        || bound.names.len() != 1
        || environment.locals.is_some()
        || environment.substitutions.is_some()
        || !evaluator.program().is_constant(&bound.set)
    {
        return Ok(None);
    }
    let failure = |error| failure_from_evaluation_error(&error);
    let choice = match &bound.set.kind {
        NodeKind::SetOf(items) if items.len() == 1 => None,
        NodeKind::Image { bounds, .. } => {
            let slots = evaluator
                .slots(bounds, environment, States::empty())
                .map_err(failure)?;
            let values = {
                let mut choices = Evaluator::choices(&slots);
                let Some(values) = choices.next() else {
                    return Ok(None);
                };
                if choices.next().is_some() {
                    return Ok(None);
                }
                values
            };
            Some(Choice { slots, values })
        }
        _ => return Ok(None),
    };
    let mut constants = Vec::new();
    let (node, scope) = singleton(
        &bound.set,
        environment,
        choice.as_ref(),
        &mut std::iter::repeat_with(|| {
            let cell = Rc::new(OnceCell::new());
            constants.push(Rc::clone(&cell));
            cell
        }),
    )?;
    let domain = match &node.kind {
        NodeKind::Function { bounds, .. } if bounds.len() == 1 => &bounds[0].set,
        NodeKind::Filter { bound, .. } => &bound.set,
        _ => return Ok(None),
    };
    let value = evaluator
        .evaluate(domain, &scope, States::empty())
        .map_err(failure)?;
    Ok(matches!(
        value,
        Value::Infinite(_) | Value::Sequences(_) | Value::DeferredFilter(_)
    )
    .then(|| Step::Singleton(Rc::new(Singleton { choice, constants }))))
}

fn expand_universal<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    property: &Property,
    bounds: &'program [BoundNode],
    environment: &Environment<'program>,
    pending: &mut Vec<Property>,
    remaining: usize,
) -> Result<(), EvaluationFailure> {
    if let Some(step) = deferred_singleton(evaluator, bounds, environment)? {
        pending.push(property.descend(step));
        return Ok(());
    }
    let slots: Rc<[Slot]> = evaluator
        .slots(bounds, environment, States::empty())
        .map_err(|error| failure_from_evaluation_error(&error))?
        .into();
    let start = pending.len();
    for values in Evaluator::choices(&slots) {
        evaluator
            .check_deadline()
            .map_err(|error| failure_from_evaluation_error(&error))?;
        if pending.len() >= remaining {
            return Err(unsupported("Too many property conjuncts"));
        }
        pending.push(property.descend(Step::Choice(Rc::clone(&slots), values.into())));
    }
    if pending.len() == start {
        return Err(EvaluationFailure::TemporalTautology);
    }
    pending[start..].reverse();
    Ok(())
}

fn requires_extension(
    engine: &SpecificationEvaluator,
    configuration: &Config,
) -> Result<bool, EvaluationFailure> {
    let crate::state::SpecificationSource::Formula {
        specification_definition,
    } = engine.source
    else {
        return Ok(false);
    };
    let parts =
        crate::state::extract_specification_parts(&engine.program, specification_definition)?;
    if parts.temporal.is_empty() {
        return Ok(false);
    }
    if !parts.guards.is_empty()
        || !configuration.constraints.is_empty()
        || !configuration.action_constraints.is_empty()
    {
        return Ok(true);
    }
    let Some((next, scope)) = parts.next_action else {
        return Ok(true);
    };
    let Some((target, [])) = super::theorems::reference(next) else {
        return Ok(true);
    };
    if let Some(frame) = &scope.substitutions {
        let mut variables = std::collections::HashSet::new();
        for (parameter, binding) in &frame.entries {
            if engine.program.parameters[*parameter].variable {
                let Binding::Lazy(argument) = binding else {
                    return Ok(true);
                };
                let NodeKind::Variable(index) = argument.node.kind else {
                    return Ok(true);
                };
                if !variables.insert(index) {
                    return Ok(true);
                }
            }
        }
    }
    for (node, environment) in parts.temporal {
        let NodeKind::Fairness { action, .. } = &node.kind else {
            return Ok(true);
        };
        let same_scope = match (&scope.substitutions, &environment.substitutions) {
            (None, None) => true,
            (Some(left), Some(right)) => Rc::ptr_eq(left, right),
            _ => false,
        };
        if !same_scope
            || !matches!(super::theorems::reference(action), Some((index, [])) if index == target)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

pub(super) fn extract(
    engine: &mut SpecificationEvaluator,
    specification: &Specification,
    configuration: &mut Config,
) -> Result<Properties, EvaluationFailure> {
    let restricted =
        !configuration.properties.is_empty() && requires_extension(engine, configuration)?;
    let program = &engine.program;
    let mut evaluator = Evaluator::new(
        program,
        &mut engine.table,
        &mut engine.printed,
        &mut engine.definition_values,
        &mut engine.runtime,
    );
    let mut properties = Properties {
        requires_extension: restricted,
        ..Properties::default()
    };
    let mut remaining = EXPANSION_BUDGET;
    for name in std::mem::take(&mut configuration.properties) {
        let root = resolve_configuration_definition(program, &name)
            .ok_or_else(|| unsupported(format!("Undefined property {name}")))?;
        let property = Property {
            root,
            name: name.clone(),
            steps: Vec::new(),
        };
        if !restricted
            && specification.operator_level(&program.definitions[root].name) == Some(1)
            && !program.property_bodies.contains_key(&root)
        {
            properties.initial.push(property);
            continue;
        }
        let previous = properties.temporal.len();
        split(
            &mut evaluator,
            &engine.source,
            specification,
            &mut properties,
            property,
            &mut remaining,
        )?;
        if properties.temporal.len() > previous {
            configuration.properties.push(name);
        }
    }
    Ok(properties)
}

fn constant_theorem<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
) -> Result<bool, EvaluationFailure> {
    let program = evaluator.program();
    if let Some((index, [])) = super::theorems::reference(node)
        && program.definitions[index].constant
        && program.constant_theorem_aliases.contains(&index)
    {
        let value = evaluator
            .evaluate(node, environment, States::empty())
            .map_err(|error| failure_from_evaluation_error(&error))?;
        if !matches!(value, Value::Boolean(true)) {
            let name = &program.definitions[index].name;
            return Err(EvaluationFailure::Configuration(format!(
                "The spec is trivially false because {name} is false."
            )));
        }
        return Ok(true);
    }
    Ok(false)
}

fn split(
    evaluator: &mut Evaluator<'_, '_>,
    source: &crate::state::SpecificationSource,
    specification: &Specification,
    properties: &mut Properties,
    property: Property,
    remaining: &mut usize,
) -> Result<(), EvaluationFailure> {
    let program = evaluator.program();
    let configured_name = property.name.clone();
    let premise = match source {
        crate::state::SpecificationSource::Formula {
            specification_definition,
        } => Some(*specification_definition),
        _ => None,
    };
    let mut pending = vec![property];
    while let Some(part) = pending.pop() {
        if *remaining == 0 || part.steps.len() >= EXPANSION_LIMIT {
            return Err(unsupported("Recursive or deeply nested temporal formula"));
        }
        *remaining -= 1;
        let (node, environment) = part.resolve(program)?;
        if constant_theorem(evaluator, node, &environment)? {
            continue;
        }
        match &node.kind {
            NodeKind::Implies(left, _)
                if environment.substitutions.is_none()
                    && matches!(super::theorems::reference(left), Some((target, [])) if Some(target) == premise) =>
            {
                pending.push(part.descend(Step::Conclusion));
            }
            _ if properties.requires_extension
                && (matches!(node.kind, NodeKind::Always(_))
                    || !contains_temporal_split(program, node, &environment, 0)) =>
            {
                let mut formula = part;
                formula.name.clone_from(&configured_name);
                properties.temporal.push(formula);
            }
            NodeKind::Always(inner) if matches!(inner.kind, NodeKind::Square { .. }) => {
                properties.actions.push(part.descend(Step::Unbox));
            }
            NodeKind::Always(inner)
                if !contains_temporal_split(program, inner, &environment, 0) =>
            {
                properties
                    .invariants
                    .push(part.invariant(program, specification, inner));
            }
            NodeKind::And(..) => {
                pending.push(part.descend(Step::Conjunct(1)));
                pending.push(part.descend(Step::Conjunct(0)));
            }
            NodeKind::ConjunctionList(items) => {
                if items.len() > *remaining {
                    return Err(unsupported("Too many property conjuncts"));
                }
                pending.extend(
                    (0..items.len())
                        .rev()
                        .map(|index| part.descend(Step::Conjunct(index))),
                );
            }
            _ if !contains_temporal_split(program, node, &environment, 0) => {
                properties.initial.push(part.named(program, node));
            }
            NodeKind::Quantified {
                junction: Junction::Conjunction,
                bounds,
                ..
            } => {
                expand_universal(
                    evaluator,
                    &part,
                    bounds,
                    &environment,
                    &mut pending,
                    *remaining,
                )?;
            }
            NodeKind::Call {
                callee: Callee::Definition(_),
                ..
            }
            | NodeKind::Instance { .. }
            | NodeKind::Let { .. }
            | NodeKind::Local(_)
            | NodeKind::Call {
                callee: Callee::Local(_),
                ..
            } => pending.push(part.named(program, node).descend(Step::Expand)),
            _ => {
                let mut formula = part;
                formula.name.clone_from(&configured_name);
                properties.temporal.push(formula);
            }
        }
    }
    Ok(())
}
