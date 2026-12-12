use earnest_tla_evaluator::{
    EvaluationFailure, InvariantPolicy, Limits, Report, SearchOptions, Strategy, SuccessorPolicy,
    TraceMode, Violation,
};
use earnest_tla_syntax::{parse_config, read};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

enum Output {
    Text,
    Tool,
}

impl Output {
    fn message(&self, code: u16, class: u8, message: &str) {
        let mut output = io::stdout().lock();
        match self {
            Self::Text => {
                let prefix = match class {
                    1 => "Error: ",
                    3 => "Warning: ",
                    4 => "State ",
                    _ => "",
                };
                drop(writeln!(output, "{prefix}{message}"));
            }
            Self::Tool => drop(writeln!(
                output,
                "@!@!@STARTMSG {code}:{class} @!@!@\n{message}\n@!@!@ENDMSG {code} @!@!@"
            )),
        }
    }

    fn detail(&self, report: &Report, reason: &str) -> String {
        let (code, lines) = match (self, &report.evaluation_error) {
            (Self::Tool, Some(EvaluationFailure::UndefinedTemporalIdentifier(lines))) => {
                (2280, lines)
            }
            (Self::Tool, Some(EvaluationFailure::ExpectedBoolean(lines))) => (2215, lines),
            _ => return reason.to_owned(),
        };
        let message = lines.join("\n");
        let detail = message.trim_start_matches("Error: ");
        let Some(prefix) = reason.strip_suffix(detail) else {
            return reason.to_owned();
        };
        format!("{prefix}@!@!@STARTMSG {code}:0 @!@!@\n{detail}\n@!@!@ENDMSG {code} @!@!@")
    }

    fn trace(&self, report: &Report) {
        if report.trace.is_empty() {
            return;
        }
        if report.standalone_error
            && let Some(state) = report.trace.last()
        {
            self.message(2120, 0, "The error state is:\n");
            self.message(2216, 4, &format!(":\n{state}\n"));
            return;
        }
        if matches!(report.violation, Some(Violation::Temporal(_))) {
            self.message(
                2264,
                1,
                "The following behavior constitutes a counter-example:",
            );
        } else {
            self.message(2121, 1, "The behavior up to this point is:");
        }
        for (index, state) in report.trace.iter().enumerate() {
            let label = if index == 0 {
                "Initial predicate"
            } else {
                "Next"
            };
            self.message(2217, 4, &format!("{}: <{label}>\n{state}\n", index + 1));
        }
        if let Some(index) = report.loop_start {
            if index + 1 == report.trace.len() {
                self.message(2218, 4, &format!("{}: Stuttering", index + 2));
            } else {
                self.message(2122, 0, &format!("Back to state {}", index + 1));
            }
        }
    }

    fn invariant(&self, name: &str, report: &Report) {
        if let [initial] = report.trace.as_slice()
            && !report.standalone_error
        {
            self.message(
                2107,
                1,
                &format!("Invariant {name} is violated by the initial state:\n{initial}"),
            );
        } else {
            self.message(2110, 1, &format!("Invariant {name} is violated."));
            self.trace(report);
        }
    }

    fn property(&self, violation: &Violation, report: &Report) {
        match violation {
            Violation::InitialProperty(name) => {
                if let [initial] = report.trace.as_slice() {
                    self.message(
                        2108,
                        1,
                        &format!("Property {name} is violated by the initial state:\n{initial}"),
                    );
                }
            }
            Violation::ActionProperty(name) => {
                self.message(2112, 1, &format!("Action property {name} is violated."));
                self.trace(report);
            }
            Violation::Invariant(name) => self.invariant(name, report),
            _ => {}
        }
    }

    fn report(&self, report: &Report, strategy: Strategy) -> u8 {
        for line in &report.printed {
            drop(writeln!(io::stdout().lock(), "{line}"));
        }
        let exit = if let Some(Violation::Invariant(name)) = &report.violation {
            self.invariant(name, report);
            12
        } else if let Some(
            violation @ (Violation::InitialProperty(_) | Violation::ActionProperty(_)),
        ) = &report.violation
        {
            self.property(violation, report);
            13
        } else if let Some(reason) = &report.failure {
            let (code, exit, message) = match &report.violation {
                Some(Violation::Assumption) => {
                    self.message(
                        if report.evaluation_error.is_some() {
                            2105
                        } else {
                            2104
                        },
                        1,
                        reason,
                    );
                    return 10;
                }
                Some(Violation::InitialEvaluationError) => {
                    let undefined = matches!(
                        report.evaluation_error,
                        Some(EvaluationFailure::UndefinedTemporalIdentifier(_))
                    );
                    let status = if undefined { 151 } else { 75 };
                    match report.trace.first() {
                        Some(state) => {
                            let detail = self.detail(report, reason);
                            (
                                2102,
                                status,
                                format!("{detail}\nWhile working on the initial state:\n{state}"),
                            )
                        }
                        None => (1000, status, reason.clone()),
                    }
                }
                Some(Violation::Periodic) => (2104, 10, reason.clone()),
                Some(Violation::IncompleteSuccessor) => (2109, 75, reason.clone()),
                Some(Violation::InvariantError) => (2111, 76, self.detail(report, reason)),
                Some(Violation::ActionPropertyError) => (2113, 75, reason.clone()),
                Some(Violation::Deadlock) => (2114, 11, "Deadlock reached.".to_owned()),
                Some(Violation::Temporal(name)) => (
                    2116,
                    if report.loop_start.is_some() { 13 } else { 12 },
                    format!("Temporal property {name} was violated."),
                ),
                Some(Violation::PostconditionError) => (2405, 10, reason.clone()),
                Some(Violation::Postcondition(_)) => (2404, 10, reason.clone()),
                Some(Violation::Unwitnessed(_)) => (2780, 10, reason.clone()),
                None if matches!(
                    report.evaluation_error,
                    Some(EvaluationFailure::FailedAssert(_))
                ) =>
                {
                    (2132, 14, reason.clone())
                }
                _ => (1000, 75, self.detail(report, reason)),
            };
            self.message(code, 1, &message);
            if !matches!(report.violation, Some(Violation::InitialEvaluationError)) {
                self.trace(report);
            }
            exit
        } else {
            if matches!(
                strategy,
                Strategy::BreadthFirst | Strategy::IterativeDeepening(_)
            ) {
                self.message(
                    2193,
                    0,
                    "Model checking completed. No error has been found.",
                );
            }
            0
        };
        for name in &report.failed_postconditions {
            self.message(2404, 1, &format!("Postcondition {name} is false."));
        }
        for message in &report.postcondition_errors {
            self.message(2405, 1, message);
        }
        self.summary(report, strategy);
        exit
    }

    fn summary(&self, report: &Report, strategy: Strategy) {
        if let Strategy::SimulateTraces { seed, .. } = strategy {
            let seed = seed.cast_signed();
            self.message(
                2210,
                0,
                &format!(
                    "The number of states generated: {}\nSimulation using seed {seed} and aril {}",
                    report.generated, report.aril
                ),
            );
        } else if matches!(strategy, Strategy::IterativeDeepening(_)) {
            self.message(
                2204,
                0,
                &format!(
                    "{} states generated, {} distinct states found.",
                    report.generated, report.distinct
                ),
            );
        } else if !matches!(
            report.violation,
            Some(Violation::Invariant(_) | Violation::InitialProperty(_))
        ) || report.trace.len() != 1
        {
            self.statistics(report);
        }
    }

    fn statistics(&self, report: &Report) {
        self.message(
            2199,
            0,
            &format!(
                "{} states generated, {} distinct states found, {} states left on queue.",
                report.generated, report.distinct, report.remaining
            ),
        );
        self.message(
            2194,
            0,
            &format!(
                "The depth of the complete state graph search is {}.",
                report.depth
            ),
        );
    }
}

fn extension(name: &str, suffix: &str) -> PathBuf {
    if name.ends_with(suffix) {
        PathBuf::from(name)
    } else {
        PathBuf::from(format!("{name}{suffix}"))
    }
}

fn source(path: &Path, status: u8) -> Result<String, (u8, String)> {
    fs::read_to_string(path).map_err(|error| (status, format!("{}: {error}", path.display())))
}

pub(crate) fn validate_module_name(module: &Path, declared: &str) -> Result<(), String> {
    if let Some(stem) = module.file_stem().and_then(std::ffi::OsStr::to_str)
        && stem != declared
    {
        return Err(format!(
            "File name '{stem}' does not match the name '{declared}' of the top level module it contains."
        ));
    }
    Ok(())
}

fn load_model(
    module: &Path,
    configuration: Option<PathBuf>,
) -> Result<
    (
        earnest_tla_syntax::Specification,
        earnest_tla_syntax::Config,
    ),
    (u8, String),
> {
    let directory = module.parent().unwrap_or_else(|| Path::new("."));
    let configuration = configuration.map_or_else(
        || module.with_extension("cfg"),
        |path| {
            if path.exists() {
                path
            } else {
                directory.join(path)
            }
        },
    );
    let libraries = std::env::var_os("TLA_LIBRARY").unwrap_or_default();
    let specification = read(&source(module, 150)?, &|name| {
        std::iter::once(directory.to_owned())
            .chain(std::env::split_paths(&libraries))
            .find_map(|folder| fs::read_to_string(folder.join(format!("{name}.tla"))).ok())
    })
    .map_err(|error| (150, error.to_string()))?;
    validate_module_name(module, &specification.root.name.text).map_err(|error| (150, error))?;
    let configuration =
        parse_config(&source(&configuration, 151)?).map_err(|error| (151, error.to_string()))?;
    Ok((specification, configuration))
}

fn trace_count(argument: &str) -> Result<usize, (u8, String)> {
    argument
        .strip_prefix("num=")
        .and_then(|count| count.parse::<usize>().ok())
        .filter(|&count| count > 0 && i32::try_from(count).is_ok())
        .ok_or_else(|| {
            (
                1,
                "Expected -simulate num=N with a positive trace count".to_owned(),
            )
        })
}

fn search_strategy(
    traces: Option<usize>,
    depth: Option<usize>,
    seed: Option<u64>,
    dfid: Option<usize>,
) -> Result<Strategy, (u8, String)> {
    if let Some(level) = dfid {
        if traces.is_some() || depth.is_some() {
            return Err((1, "Cannot combine -dfid with simulation options".to_owned()));
        }
        return Ok(Strategy::IterativeDeepening(level.saturating_sub(1)));
    }
    if let Some(traces) = traces {
        Ok(Strategy::SimulateTraces {
            traces,
            depth: depth.unwrap_or(100),
            seed: seed.unwrap_or_default(),
        })
    } else if depth.is_some() {
        Err((1, "Use -simulate with -depth".to_owned()))
    } else {
        Ok(Strategy::BreadthFirst)
    }
}

fn fingerprint_polynomial(
    value: &str,
) -> Result<earnest_tla_evaluator::FingerprintPolynomial, (u8, String)> {
    value
        .parse::<usize>()
        .ok()
        .and_then(earnest_tla_evaluator::FingerprintPolynomial::at)
        .ok_or_else(|| (1, "Invalid fingerprint polynomial index".to_owned()))
}

fn random_parameter(value: &str, name: &str) -> Result<i64, (u8, String)> {
    value
        .parse()
        .map_err(|_| (1, format!("Invalid random {name}")))
}

fn simulation_depth(value: &str) -> Result<usize, (u8, String)> {
    value
        .parse::<i32>()
        .ok()
        .and_then(|depth| usize::try_from(if depth == -1 { i32::MAX } else { depth }).ok())
        .ok_or_else(|| (1, "Invalid simulation depth".to_owned()))
}

fn depth_limit(value: &str) -> Result<usize, (u8, String)> {
    value
        .parse::<i32>()
        .ok()
        .and_then(|bound| usize::try_from(bound).ok())
        .ok_or_else(|| (1, "Expected a nonnegative integer for -dfid".to_owned()))
}

fn evaluation_error(error: &EvaluationFailure) -> (u8, String) {
    let status = match error {
        EvaluationFailure::Configuration(_) => 151,
        EvaluationFailure::InvalidInvariant(_) => 76,
        EvaluationFailure::TemporalTautology => 77,
        EvaluationFailure::Unsupported(_) => 255,
        _ => 75,
    };
    (status, error.to_string())
}

fn execute(arguments: &[String], output: &Output) -> Result<(Report, Strategy), (u8, String)> {
    let successor_policy = if arguments.iter().any(|argument| argument == "-nowarning") {
        SuccessorPolicy::Enumerate
    } else {
        SuccessorPolicy::Evaluate
    };
    let mut arguments = arguments.iter().peekable();
    let mut module = None;
    let mut configuration = None;
    let mut deadlock = None;
    let mut simulation_traces = None;
    let mut dfid = None;
    let mut depth = None;
    let mut seed = None;
    let mut aril = 0;
    let mut trace_mode = TraceMode::Full;
    let mut polynomial = earnest_tla_evaluator::FingerprintPolynomial::default();
    let notify = |report: &Report| {
        if let Some(violation) = &report.violation {
            output.property(violation, report);
        }
    };
    let mut policy = InvariantPolicy::Stop;
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| (1, format!("Missing value for {argument}")))
        };
        match argument.as_str() {
            "-simulate" => {
                simulation_traces = Some(
                    match arguments.next_if(|option| option.starts_with("num=")) {
                        Some(option) => trace_count(option)?,
                        None => usize::MAX,
                    },
                );
            }
            "-depth" => depth = Some(simulation_depth(value()?)?),
            "-fp" => polynomial = fingerprint_polynomial(value()?)?,
            "-dfid" => dfid = Some(depth_limit(value()?)?),
            "-seed" => seed = Some(random_parameter(value()?, "seed")?.cast_unsigned()),
            "-aril" => {
                aril = u64::try_from(random_parameter(value()?, "aril")?).unwrap_or_default();
            }
            "-config" => configuration = Some(extension(value()?, ".cfg")),
            "-continue" => policy = InvariantPolicy::Continue(&notify),
            "-metadir" => {
                value()?;
            }
            "-difftrace" => trace_mode = TraceMode::Changes,
            "-deadlock" => deadlock = Some(false),
            "-workers" => {
                if value()? != "1" {
                    return Err((1, "Native TLC currently supports -workers 1".to_owned()));
                }
            }
            "-tool" | "-noGenerateSpecTE" | "-nowarning" => {}
            option if option.starts_with('-') => {
                return Err((1, format!("Unsupported TLC option {option}")));
            }
            name if module.is_none() => module = Some(extension(name, ".tla")),
            _ => return Err((1, "Expected one module".to_owned())),
        }
    }
    let strategy = search_strategy(simulation_traces, depth, seed, dfid)?;
    let module =
        module.ok_or_else(|| (1, "Missing module. Use tlc -help for usage.".to_owned()))?;
    let (specification, mut configuration) = load_model(&module, configuration)?;
    configuration.check_deadlock = deadlock.or(configuration.check_deadlock);
    SearchOptions {
        successor_policy,
        polynomial,
        seed,
        trace_mode,
    }
    .check_with_aril(
        &specification,
        &configuration,
        policy,
        Limits {
            strategy,
            max_states: usize::MAX,
            time_limit: None,
        },
        if seed.is_some() { aril } else { 0 },
    )
    .map(|report| (report, strategy))
    .map_err(|error| evaluation_error(&error))
}

pub(crate) fn run(arguments: &[String]) -> ExitCode {
    let output = if arguments.iter().any(|argument| argument == "-tool") {
        Output::Tool
    } else {
        Output::Text
    };
    if arguments
        .iter()
        .any(|argument| matches!(argument.as_str(), "-help" | "-h" | "--help" | "-version"))
    {
        output.message(2262,0,concat!("Earnest native TLC ",env!("CARGO_PKG_VERSION"),"\nUsage: tlc [-config file] [-workers 1] [-fp index] [-dfid level] [-seed n] [-aril n] [-simulate [num=N] [-depth n]] [-deadlock] [-difftrace] [-continue] [-metadir dir] [-tool] [-nowarning] [-noGenerateSpecTE] Module"));
        return ExitCode::SUCCESS;
    }
    output.message(2185, 0, "Starting Earnest native TLC");
    let status = match execute(arguments, &output) {
        Ok((report, strategy)) => {
            if !arguments.iter().any(|argument| argument == "-nowarning") {
                for warning in &report.warnings {
                    output.message(2140, 3, warning);
                }
            }
            output.report(&report, strategy)
        }
        Err((status, message)) => {
            output.message(
                if status == 77 { 2253 } else { 1000 },
                1,
                message.strip_prefix("Error: ").unwrap_or(&message),
            );
            status
        }
    };
    output.message(2186, 0, "Finished");
    ExitCode::from(status)
}
