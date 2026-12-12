use std::fs;
use std::path::Path;
use std::time::Duration;

use earnest_tla_evaluator::{InvariantPolicy, Limits, Strategy, Violation, check_with_progress};
use earnest_tla_syntax::{parse_config, read};

use crate::arguments::Check;
use crate::commands::Exit;
use crate::print::to_stdout;

fn source(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))
}

pub(crate) fn run(arguments: &Check) -> Result<Exit, String> {
    let module = &arguments.module;
    let configuration = arguments
        .config
        .clone()
        .unwrap_or_else(|| module.with_extension("cfg"));
    let directory = module.parent().unwrap_or_else(|| Path::new("."));
    let specification = read(&source(module)?, &|name| {
        let file = format!("{name}.tla");
        std::iter::once(directory)
            .chain(arguments.libraries.iter().map(std::path::PathBuf::as_path))
            .find_map(|folder| fs::read_to_string(folder.join(&file)).ok())
    })
    .map_err(|problem| format!("{}: {problem}", module.display()))?;
    crate::tlc::validate_module_name(module, &specification.root.name.text)?;
    let configuration = parse_config(&source(&configuration)?)
        .map_err(|problem| format!("{}: {problem}", configuration.display()))?;
    let strategy = if arguments.simulate {
        Strategy::Simulate {
            depth: arguments.depth.unwrap_or(100),
            seed: arguments.seed.unwrap_or_default(),
        }
    } else if let Some(depth) = arguments.iterative_deepening {
        Strategy::IterativeDeepening(depth)
    } else {
        Strategy::BreadthFirst
    };
    let limits = Limits {
        strategy,
        max_states: arguments.max_states,
        time_limit: arguments.time_limit.map(Duration::from_secs),
    };
    let result = check_with_progress(
        &specification,
        &configuration,
        InvariantPolicy::Stop,
        limits,
    )
    .map_err(|failure| failure.to_string())?;
    for warning in &result.warnings {
        to_stdout(&format!("Warning: {warning}"));
    }
    for line in &result.printed {
        to_stdout(line);
    }
    let success = if result.exit_requested {
        "Incomplete: the model requested an early exit"
    } else if arguments.simulate {
        "Simulation finished without a violation"
    } else {
        "Passed"
    };
    to_stdout(result.failure.as_deref().unwrap_or(success));
    for name in &result.failed_postconditions {
        to_stdout(&format!("Postcondition {name} is false."));
    }
    for message in &result.postcondition_errors {
        to_stdout(message);
    }
    for (index, state) in result.trace.iter().enumerate() {
        to_stdout(&format!("State {}:\n{state}", index + 1));
    }
    if let Some(index) = result.loop_start {
        to_stdout(&format!("Back to state {}", index + 1));
    }
    to_stdout(&format!(
        "{} states generated, {} distinct states found",
        result.generated, result.distinct
    ));
    Ok(
        if result.evaluation_error.is_some()
            || matches!(result.violation, Some(Violation::PostconditionError))
        {
            Exit::Misused
        } else if result.failure.is_some() || result.exit_requested {
            Exit::Failed
        } else {
            Exit::Passed
        },
    )
}
