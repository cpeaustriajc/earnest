use super::{EvaluationFailure, SpecificationEvaluator};
use crate::program::{
    Callee, DefinitionBody, DefinitionNode, InstanceStep, InstanceTarget, Node, NodeKind, Program,
};
use crate::state::{SpecificationSource, resolve_configuration_definition};
use earnest_tla_syntax::Config;

pub(super) fn prepare(
    engine: &mut SpecificationEvaluator,
    configuration: &Config,
) -> Result<(), EvaluationFailure> {
    let program = &mut engine.program;
    if program.theorems.is_empty() {
        return Ok(());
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
            remaining: 4096,
        };
        if let Some(body) = expansion.property(index, &[], 0)? {
            expansion.program.property_bodies.insert(index, body);
        }
    }
    Ok(())
}

fn rejected(kind: &str, name: &str) -> EvaluationFailure {
    EvaluationFailure::Configuration(format!(
        "The {kind} {name} is a theorem that TLC cannot check."
    ))
}

fn reference(node: &Node) -> Option<(usize, &[InstanceStep])> {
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
