use super::{
    EvaluationFailure, Evaluator, SpecificationEvaluator, failure_from_evaluation_error, invalid,
};
use crate::state;
use earnest_tla_syntax::{Config, Specification};
use earnest_tla_values::Value;

pub(super) fn view(
    specification: &Specification,
    configuration: &Config,
) -> Result<(), EvaluationFailure> {
    if let Some(view) = &configuration.view
        && specification.operator_level(view) == Some(0)
    {
        return Err(EvaluationFailure::Configuration(format!(
            "The view function {view} cannot be a constant."
        )));
    }
    Ok(())
}

fn configured_operator(
    program: &state::Program,
    kind: &str,
    name: &str,
) -> Result<usize, EvaluationFailure> {
    let Some(index) = state::resolve_configuration_definition(program, name) else {
        return Err(EvaluationFailure::Configuration(format!(
            "The {kind} {name} specified in the configuration file\nis not defined in the specification."
        )));
    };
    if !program.definitions[index].parameters.is_empty() {
        return Err(EvaluationFailure::Configuration(format!(
            "TLC requires {kind} not to take any argument, but one was given: {name}"
        )));
    }
    Ok(index)
}

pub(super) fn predicates(
    evaluator: &mut SpecificationEvaluator,
    specification: &Specification,
    configuration: &mut Config,
) -> Result<(), EvaluationFailure> {
    for (kind, configured) in [
        ("rlreward", &configuration.reward),
        ("periodic", &configuration.periodic),
    ] {
        if let Some(name) = configured {
            configured_operator(&evaluator.program, kind, name)?;
        }
    }
    for (kind, names) in [
        ("invariant", &mut configuration.invariants),
        ("constraint", &mut configuration.constraints),
        ("action constraint", &mut configuration.action_constraints),
        ("property", &mut configuration.properties),
    ] {
        let mut active = Vec::new();
        for name in names.drain(..) {
            let index = configured_operator(&evaluator.program, kind, &name)?;
            let definition = &evaluator.program.definitions[index];
            let level = specification.operator_level(&definition.name);
            if kind == "property" && level == Some(2) {
                return Err(EvaluationFailure::Configuration(format!(
                    "The formula {name} is an action-level formula. Use a temporal formula such as [][A]_vars."
                )));
            }
            if kind == "invariant" && matches!(level, Some(2..)) {
                return Err(EvaluationFailure::InvalidInvariant(format!(
                    "The invariant {name} is not a state predicate (one with no primes or temporal operators)."
                )));
            }
            if definition.constant && level == Some(0) {
                let value = evaluator.evaluate_operator(&name, state::States::empty())?;
                if !matches!(value, Value::Boolean(true)) {
                    return Err(EvaluationFailure::Configuration(format!(
                        "The {kind} of {name} is equal to {}",
                        value.print_pretty().map_err(|error| invalid(&error))?
                    )));
                }
            } else {
                if !evaluator.has_next()
                    && (kind == "invariant" || (kind == "property" && level == Some(3)))
                {
                    return Err(EvaluationFailure::Configuration(
                        "The configuration file did not specify the next-state relation."
                            .to_owned(),
                    ));
                }
                active.push(name);
            }
        }
        *names = active;
    }
    for (kind, name) in [
        ("initial predicate", &configuration.init),
        ("next state action", &configuration.next),
    ] {
        if let Some(name) = name
            && let Some(index) = state::resolve_configuration_definition(&evaluator.program, name)
            && evaluator.program.definitions[index].constant
            && specification.operator_level(&evaluator.program.definitions[index].name) == Some(0)
        {
            return Err(EvaluationFailure::Configuration(format!(
                "The {kind} {name} cannot be a constant."
            )));
        }
    }
    validate_specification(evaluator)
}

fn variable_conjunct(
    program: &state::Program,
    node: &state::Node,
    environment: &state::Environment<'_>,
) -> Option<EvaluationFailure> {
    let index = match node.kind {
        state::NodeKind::Variable(index) => index,
        state::NodeKind::Parameter(identity) if environment.substitution(identity).is_none() => {
            let crate::program::RootFallback::Variable(index) =
                program.parameters[identity].root_fallback?
            else {
                return None;
            };
            index
        }
        _ => return None,
    };
    let (module, start) = program.variable_locations.get(&index)?;
    let name = &program.variables[index];
    let line = start.line;
    let column = start.column;
    let end = column + name.chars().count() - 1;
    let module = &program.module_names[*module];
    Some(EvaluationFailure::Configuration(format!(
        "The operator {name}, which equals line {line}, col {column} to line {line}, col {end} of module {module},\ncannot be used as a spec"
    )))
}

fn validate_specification(engine: &mut SpecificationEvaluator) -> Result<(), EvaluationFailure> {
    let state::SpecificationSource::Formula {
        specification_definition,
    } = engine.source
    else {
        return Ok(());
    };
    let program = &engine.program;
    let parts = state::extract_specification_parts(program, specification_definition)?;
    let mut evaluator = Evaluator::new(
        program,
        &mut engine.table,
        &mut engine.printed,
        &mut engine.definition_values,
        &mut engine.runtime,
    );
    for (node, environment) in parts.initial_predicates {
        if let Some(failure) = variable_conjunct(program, node, &environment) {
            return Err(failure);
        }
        let state::NodeKind::Call {
            callee: state::Callee::Definition(index),
            arguments,
        } = &node.kind
        else {
            continue;
        };
        let mut remaining = state::EXPANSION_LIMIT;
        if !arguments.is_empty()
            || environment.locals.is_some()
            || environment.substitutions.is_some()
            || !closed_expression(program, node, &environment, &mut remaining)
        {
            continue;
        }
        let name = &program.definitions[*index].name;
        match evaluator
            .evaluate(node, &environment, state::States::empty())
            .map_err(|error| failure_from_evaluation_error(&error))?
        {
            Value::Boolean(true) => {}
            Value::Boolean(false) => {
                return Err(EvaluationFailure::Configuration(format!(
                    "The spec is trivially false because {name} is false."
                )));
            }
            _ => {
                return Err(EvaluationFailure::Configuration(format!(
                    "The specification conjunct {name} is not a Boolean."
                )));
            }
        }
    }
    Ok(())
}

fn closed_expression<'program>(
    program: &'program state::Program,
    node: &'program state::Node,
    environment: &state::Environment<'program>,
    remaining: &mut usize,
) -> bool {
    use state::{Argument, Binding, Callee, DefinitionBody, InstanceTarget, NodeKind};
    if *remaining == 0 {
        return false;
    }
    *remaining -= 1;
    if program.is_constant(node) {
        return true;
    }
    let (callee, arguments, target) = match &node.kind {
        NodeKind::Parameter(identity) => {
            let Some(Binding::Lazy(value)) = environment.substitution(*identity) else {
                return false;
            };
            return closed_expression(program, value.node, &value.environment, remaining);
        }
        NodeKind::Call { callee, arguments } => (callee, arguments, environment.clone()),
        NodeKind::Instance {
            steps,
            target: InstanceTarget::Call { callee, arguments },
        } => {
            if !steps.iter().flat_map(|step| &step.arguments).all(
                |argument| matches!(argument, Argument::Value(value) if program.is_constant(value)),
            ) {
                return false;
            }
            let Ok(target) = Evaluator::enter_instance_steps(program, steps, environment) else {
                return false;
            };
            (callee, arguments, target)
        }
        _ => return false,
    };
    for argument in arguments {
        let Argument::Value(value) = argument else {
            return false;
        };
        if !closed_expression(program, value, environment, remaining) {
            return false;
        }
    }
    match callee {
        Callee::BuiltIn(operator) => !crate::program::is_side_effect(*operator),
        Callee::Definition(index) => {
            let (resolved, _) = program.resolve_definition_index(*index);
            match &program.definitions[resolved].body {
                DefinitionBody::BuiltIn(operator) => !crate::program::is_side_effect(*operator),
                DefinitionBody::Expression(body) => {
                    closed_expression(program, body, &target, remaining)
                }
                _ => false,
            }
        }
        _ => false,
    }
}
