use super::{EvaluationFailure, SpecificationEvaluator, temporal};
use crate::evaluate::{Environment, Evaluator, States};
use crate::program::{
    Callee, DefinitionBody, DefinitionNode, InstanceStep, InstanceTarget, Node, NodeKind, Program,
};
use crate::state::{SpecificationSource, resolve_configuration_definition};
use earnest_tla_syntax::Config;

const PROPERTY_EXPANSION_LIMIT: usize = 4096;

pub(super) fn prepare(
    engine: &mut SpecificationEvaluator,
    configuration: &Config,
    source: &earnest_tla_syntax::Specification,
) -> Result<(), EvaluationFailure> {
    let program = std::rc::Rc::get_mut(&mut engine.program)
        .expect("theorems are prepared before the program is shared");
    if program.theorems.is_empty() {
        return Ok(());
    }
    for (name, symbol) in &program.root_symbols {
        if let crate::program::RootSymbol::Definition(index) = symbol
            && !program.theorem_names.contains(name)
            && source.operator_level(name) == Some(0)
            && program.definitions[*index].parameters.is_empty()
            && let DefinitionBody::Expression(body) = &program.definitions[*index].body
            && let Some((target, _)) = reference(body)
            && (program.theorems.contains(&target)
                || program
                    .theorem_names
                    .contains(&program.definitions[target].name))
        {
            program.constant_theorem_aliases.insert(*index);
        }
    }
    for name in &configuration.invariants {
        if program.theorem_names.contains(name) {
            return Err(rejected("invariant", name));
        }
    }
    let specification = match engine.source {
        SpecificationSource::Formula {
            specification_definition,
        } => Some(specification_definition),
        _ => None,
    };
    for name in &configuration.properties {
        let Some(index) = resolve_configuration_definition(program, name) else {
            continue;
        };
        let mut expansion = Expansion {
            program,
            specification,
            remaining: PROPERTY_EXPANSION_LIMIT,
        };
        if let Some(body) = expansion.property(index, &[], 0)? {
            expansion.program.property_bodies.insert(index, body);
        }
    }
    let mut evaluator = Evaluator::new(
        program,
        &mut engine.table,
        &mut engine.printed,
        &mut engine.definition_values,
        &mut engine.runtime,
    );
    for name in &configuration.properties {
        if let Some(index) = resolve_configuration_definition(program, name)
            && !program.constant_theorem_aliases.contains(&index)
            && let Some(body) = program.property_body(index)
        {
            let mut remaining = PROPERTY_EXPANSION_LIMIT;
            validate_nested(
                &mut evaluator,
                body,
                &Environment::empty(),
                specification,
                0,
                &mut remaining,
            )?;
        }
    }
    Ok(())
}

fn validate_nested<'program>(
    evaluator: &mut Evaluator<'program, '_>,
    node: &'program Node,
    environment: &Environment<'program>,
    specification: Option<usize>,
    depth: usize,
    remaining: &mut usize,
) -> Result<(), EvaluationFailure> {
    let program = evaluator.program();
    if depth >= super::super::EXPANSION_LIMIT || *remaining == 0 {
        return Err(super::unsupported(
            "Recursive or deeply nested theorem property",
        ));
    }
    *remaining -= 1;
    let mut descend = |body, context: &Environment<'program>| {
        validate_nested(
            evaluator,
            body,
            context,
            specification,
            depth + 1,
            remaining,
        )
    };
    match &node.kind {
        NodeKind::Let { definitions, body } => {
            descend(body, &Evaluator::let_environment(definitions, environment))
        }
        NodeKind::And(left, right) => {
            descend(left, environment)?;
            descend(right, environment)
        }
        NodeKind::ConjunctionList(items) => {
            for item in items {
                descend(item, environment)?;
            }
            Ok(())
        }
        NodeKind::Quantified {
            junction: crate::program::Junction::Conjunction,
            bounds,
            body,
        } => {
            let slots = evaluator
                .slots(bounds, environment, States::empty())
                .map_err(|error| super::failure_from_evaluation_error(&error))?;
            if evaluator.observed_runtime {
                return Err(super::unsupported(
                    "Runtime-dependent domain in a theorem property",
                ));
            }
            for choice in Evaluator::choices(&slots) {
                let bound = Evaluator::bind_choice(&slots, &choice, environment)
                    .map_err(|error| super::failure_from_evaluation_error(&error))?;
                validate_nested(evaluator, body, &bound, specification, depth + 1, remaining)?;
            }
            Ok(())
        }
        NodeKind::Call {
            callee: Callee::Local(_) | Callee::Definition(_),
            ..
        }
        | NodeKind::Instance { .. }
        | NodeKind::Local(_) => {
            if let Some((index, steps)) = reference(node)
                && program.theorems.contains(&index)
            {
                let DefinitionBody::Expression(Node {
                    kind: NodeKind::Implies(left, right),
                    ..
                }) = &program.definitions[index].body
                else {
                    return Err(rejected("property", &program.definitions[index].name));
                };
                if !steps.is_empty()
                    || environment.substitutions.is_some()
                    || !matches!(reference(left), Some((target, [])) if Some(target) == specification)
                {
                    return Err(rejected("property", &program.definitions[index].name));
                }
                return descend(right, environment);
            }
            if let Some((index, _)) = reference(node)
                && program.constant_theorem_aliases.contains(&index)
            {
                return Ok(());
            }
            if let Ok((inner, bound)) = temporal::definition(program, node, environment) {
                descend(inner, &bound)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn rejected(kind: &str, name: &str) -> EvaluationFailure {
    EvaluationFailure::Configuration(format!(
        "The {kind} {name} is a theorem that TLC cannot check."
    ))
}

pub(super) fn reference(node: &Node) -> Option<(usize, &[InstanceStep])> {
    match &node.kind {
        NodeKind::Call {
            callee: Callee::Definition(index),
            arguments,
        } if arguments.is_empty() => Some((*index, &[])),
        NodeKind::Instance {
            steps,
            target:
                InstanceTarget::Call {
                    callee: Callee::Definition(index),
                    arguments,
                },
        } if arguments.is_empty() => Some((*index, steps)),
        _ => None,
    }
}

struct Expansion<'a> {
    program: &'a mut Program,
    specification: Option<usize>,
    remaining: usize,
}

impl Expansion<'_> {
    fn property(
        &mut self,
        index: usize,
        steps: &[InstanceStep],
        depth: usize,
    ) -> Result<Option<Node>, EvaluationFailure> {
        if depth >= super::super::EXPANSION_LIMIT || self.remaining == 0 {
            return Err(super::unsupported(
                "Recursive or deeply nested theorem property",
            ));
        }
        self.remaining -= 1;
        if self.program.theorems.contains(&index) {
            let mut body = conclusion(self.program, index, steps, self.specification)?;
            self.replace_conjuncts(&mut body, depth + 1)?;
            return Ok(Some(body));
        }
        let DefinitionBody::Expression(node) = &self.program.definitions[index].body else {
            return Ok(None);
        };
        if self.program.constant_theorem_aliases.contains(&index) {
            return Ok(None);
        }
        if let Some((target, additional)) = reference(node) {
            let mut path = steps.to_vec();
            path.extend_from_slice(additional);
            let resolved = self.program.resolve_definition_index(target).0;
            let result = self.property(resolved, &path, depth + 1);
            let name = &self.program.definitions[index].name;
            if self.program.theorems.contains(&resolved)
                && self.program.theorem_names.contains(name)
                && matches!(result, Err(EvaluationFailure::Configuration(_)))
            {
                return Err(rejected("property", name));
            }
            return result;
        }
        if !matches!(node.kind, NodeKind::And(..) | NodeKind::ConjunctionList(_)) {
            return Ok(None);
        }
        let mut body = node.clone();
        if self.replace_conjuncts(&mut body, depth + 1)? {
            if !steps.is_empty() {
                return Err(super::unsupported(
                    "Theorem conjunction through an instance",
                ));
            }
            return Ok(Some(body));
        }
        Ok(None)
    }

    fn replace_conjuncts(
        &mut self,
        node: &mut Node,
        depth: usize,
    ) -> Result<bool, EvaluationFailure> {
        if let Some((index, steps)) = reference(node)
            && let Some(body) =
                self.property(self.program.resolve_definition_index(index).0, steps, depth)?
        {
            *node = body;
            return Ok(true);
        }
        let mut changed = false;
        match &mut node.kind {
            NodeKind::And(left, right) => {
                changed |= self.replace_conjuncts(left, depth)?;
                changed |= self.replace_conjuncts(right, depth)?;
            }
            NodeKind::ConjunctionList(items) => {
                for item in items {
                    changed |= self.replace_conjuncts(item, depth)?;
                }
            }
            _ => {}
        }
        Ok(changed)
    }
}

fn conclusion(
    program: &mut Program,
    index: usize,
    steps: &[InstanceStep],
    specification: Option<usize>,
) -> Result<Node, EvaluationFailure> {
    let theorem = &program.definitions[index];
    let error = || rejected("property", &theorem.name);
    let DefinitionBody::Expression(Node {
        kind: NodeKind::Implies(left, right),
        ..
    }) = &theorem.body
    else {
        return Err(error());
    };
    let (premise, inner) = reference(left).ok_or_else(error)?;
    let configured = specification.ok_or_else(error)?;
    if steps.is_empty() && inner.is_empty() && premise == configured {
        return Ok(*right.clone());
    }
    let DefinitionBody::Expression(body) = &program.definitions[configured].body else {
        return Err(error());
    };
    let (target, expected) = reference(body).ok_or_else(error)?;
    if expected.is_empty()
        || target != premise
        || expected.iter().any(|step| !step.arguments.is_empty())
        || !steps
            .iter()
            .chain(inner)
            .map(|step| (step.source, step.arguments.is_empty()))
            .eq(expected.iter().map(|step| (step.source, true)))
    {
        return Err(error());
    }
    if steps.is_empty() {
        return Ok(*right.clone());
    }
    let mut result = *right.clone();
    let expression = match &mut result.kind {
        NodeKind::Always(predicate) => predicate.as_mut(),
        _ => &mut result,
    };
    let target = program.definitions.len();
    program.definitions.push(DefinitionNode {
        name: theorem.name.clone(),
        signature: theorem.signature.clone(),
        parameters: Vec::new(),
        constant: false,
        body: DefinitionBody::Expression(expression.clone()),
    });
    program.range_checks.push(None);
    expression.kind = NodeKind::Instance {
        steps: steps.to_vec(),
        target: InstanceTarget::Call {
            callee: Callee::Definition(target),
            arguments: Vec::new(),
        },
    };
    Ok(result)
}
