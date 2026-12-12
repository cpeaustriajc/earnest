use std::collections::{BTreeMap, BTreeSet};

use crate::{Place, Problem};

pub(crate) const CONSTANT_LEVEL: u8 = 0;
pub(crate) const STATE_LEVEL: u8 = 1;
pub(crate) const ACTION_LEVEL: u8 = 2;
pub(crate) const TEMPORAL_LEVEL: u8 = 3;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Contribution {
    level: u8,
    parameters: BTreeSet<usize>,
}

impl Contribution {
    fn substituted<'a>(&self, actual: &impl Fn(&usize) -> Option<&'a Levels>) -> Self {
        let mut result = Self {
            level: self.level,
            ..Self::default()
        };
        for identity in &self.parameters {
            if let Some(argument) = actual(identity) {
                result.include(argument.level, &argument.parameters);
            } else {
                result.parameters.insert(*identity);
            }
        }
        result
    }

    fn forward(
        &self,
        keys: Vec<(usize, usize)>,
        destinations: &mut BTreeMap<(usize, usize), Self>,
    ) {
        for key in keys {
            destinations
                .entry(key)
                .or_default()
                .include(self.level, &self.parameters);
        }
    }

    fn include(&mut self, level: u8, parameters: &BTreeSet<usize>) {
        self.level = self.level.max(level);
        self.parameters.extend(parameters);
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Dependencies {
    unconditional: Contribution,
    operands: BTreeMap<(usize, usize), Contribution>,
    inputs: BTreeMap<(usize, usize), Contribution>,
}

#[derive(Clone, Debug, Default)]
struct ArgumentUse {
    non_leibniz: bool,
    weighted: bool,
    maximum: u8,
    inputs: Vec<(usize, usize)>,
    operands: Vec<(usize, usize)>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Levels {
    non_leibniz: BTreeSet<usize>,
    dependencies: Option<Box<Dependencies>>,
    signature: Option<Vec<ArgumentUse>>,
    pub(crate) level: u8,
    pub(crate) parameters: BTreeSet<usize>,
    pub(crate) constraints: BTreeMap<usize, u8>,
}

impl Levels {
    pub(crate) fn is_leibniz(&self) -> bool {
        !self
            .signature
            .as_ref()
            .is_some_and(|signature| signature.iter().any(|usage| usage.non_leibniz))
    }

    fn mark_non_leibniz(&mut self, operand: &Self) {
        self.non_leibniz.extend(&operand.parameters);
        self.non_leibniz.extend(operand.constraints.keys());
    }

    pub(crate) fn of_parameter(identity: usize, level: u8) -> Self {
        Self {
            level,
            parameters: BTreeSet::from([identity]),
            ..Self::default()
        }
    }

    pub(crate) fn constrain(&mut self, identity: usize, most: u8) {
        let constraint = self.constraints.entry(identity).or_insert(most);
        *constraint = (*constraint).min(most);
    }

    pub(crate) fn add_constraints(&mut self, other: &Self) {
        self.non_leibniz.extend(&other.non_leibniz);
        if let Some(source) = &other.dependencies {
            for (key, contribution) in &source.inputs {
                self.dependencies()
                    .inputs
                    .entry(*key)
                    .or_default()
                    .include(contribution.level, &contribution.parameters);
            }
        }
        for (identity, most) in &other.constraints {
            self.constrain(*identity, *most);
        }
    }

    fn dependencies(&mut self) -> &mut Dependencies {
        self.dependencies.get_or_insert_with(|| {
            let mut dependencies = Box::<Dependencies>::default();
            dependencies
                .unconditional
                .include(self.level, &self.parameters);
            dependencies
        })
    }

    pub(crate) fn join(&mut self, other: &Self) {
        if let Some(source) = &other.dependencies {
            let target = self.dependencies();
            target
                .unconditional
                .include(source.unconditional.level, &source.unconditional.parameters);
            for (key, contribution) in &source.operands {
                target
                    .operands
                    .entry(*key)
                    .or_default()
                    .include(contribution.level, &contribution.parameters);
            }
        } else if let Some(target) = &mut self.dependencies {
            target.unconditional.include(other.level, &other.parameters);
        }
        self.level = self.level.max(other.level);
        self.parameters.extend(other.parameters.iter().copied());
        self.add_constraints(other);
    }

    pub(crate) fn instantiate(
        &mut self,
        formals: &[usize],
        operands: &[Self],
        name: &str,
        place: Place,
    ) -> Result<(), Problem> {
        if formals.is_empty() {
            return Ok(());
        }
        let operator = OperatorLevels::of_definition(self, formals);
        let mut applied = apply(
            &operator,
            &Application {
                name,
                place,
                operands,
                ranges: &[],
                bound: &[],
            },
        )?;
        applied.signature = self.signature.take();
        *self = applied;
        Ok(())
    }

    pub(crate) fn forget(&mut self, identities: &[usize]) {
        for identity in identities {
            if let Some(dependencies) = &mut self.dependencies {
                dependencies.unconditional.parameters.remove(identity);
                for contribution in dependencies
                    .operands
                    .values_mut()
                    .chain(dependencies.inputs.values_mut())
                {
                    contribution.parameters.remove(identity);
                }
            }
            self.non_leibniz.remove(identity);
            self.parameters.remove(identity);
            self.constraints.remove(identity);
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct OperatorLevels {
    non_leibniz: BTreeSet<usize>,
    non_leibniz_arguments: BTreeSet<usize>,
    dependencies: Option<Box<(Vec<usize>, Dependencies)>>,
    pub(crate) level: u8,
    pub(crate) weights: Vec<bool>,
    pub(crate) most: Vec<u8>,
    pub(crate) parameters: BTreeSet<usize>,
    pub(crate) constraints: BTreeMap<usize, u8>,
}

impl OperatorLevels {
    pub(crate) fn built_in(level: u8, most: &[u8], weights: &[bool]) -> Self {
        Self {
            level,
            dependencies: None,
            non_leibniz: BTreeSet::new(),
            non_leibniz_arguments: weights
                .iter()
                .enumerate()
                .filter_map(|(index, weighted)| (!weighted).then_some(index))
                .collect(),
            weights: weights.to_vec(),
            most: most.to_vec(),
            parameters: BTreeSet::new(),
            constraints: BTreeMap::new(),
        }
    }

    pub(crate) fn repeated(level: u8, most: u8, count: usize) -> Self {
        Self::built_in(level, &vec![most; count], &vec![true; count])
    }

    pub(crate) fn constant(arity: usize) -> Self {
        Self::repeated(CONSTANT_LEVEL, TEMPORAL_LEVEL, arity)
    }

    pub(crate) fn recursive(arity: usize) -> Self {
        Self::repeated(CONSTANT_LEVEL, ACTION_LEVEL, arity)
    }

    pub(crate) fn of_definition(body: &Levels, parameter_identities: &[usize]) -> Self {
        let mut weights = Vec::new();
        let mut most = Vec::new();
        for identity in parameter_identities {
            weights.push(body.parameters.contains(identity));
            let constraint = body.constraints.get(identity).copied();
            most.push(constraint.unwrap_or(TEMPORAL_LEVEL));
        }
        let mut remaining = body.clone();
        remaining.forget(parameter_identities);
        Self {
            dependencies: body.dependencies.as_deref().map(|dependencies| {
                Box::new((parameter_identities.to_vec(), dependencies.clone()))
            }),
            level: body.level,
            weights,
            most,
            non_leibniz_arguments: parameter_identities
                .iter()
                .enumerate()
                .filter_map(|(index, id)| body.non_leibniz.contains(id).then_some(index))
                .collect(),
            non_leibniz: remaining.non_leibniz,
            parameters: remaining.parameters,
            constraints: remaining.constraints,
        }
    }

    fn specialized(
        &self,
        application: &Application<'_>,
        deferred: &mut Levels,
    ) -> Result<Option<Self>, Problem> {
        let Some((formals, dependencies)) = self.dependencies.as_deref() else {
            return Ok(None);
        };
        let mut non_leibniz = self.non_leibniz.clone();
        let mut non_leibniz_arguments = self.non_leibniz_arguments.clone();
        let mut included = dependencies.unconditional.clone();
        let mut most = self.most.clone();
        let mut constraints = self.constraints.clone();
        let actual = |parameter: &usize| {
            formals
                .iter()
                .position(|identity| identity == parameter)
                .and_then(|index| application.operands.get(index))
        };
        let signature = |operator, position: usize| {
            actual(operator)
                .and_then(|operand| operand.signature.as_ref())
                .and_then(|signature| signature.get(position))
        };
        let unresolved = |operator: &usize, position: usize| {
            actual(operator).map_or_else(
                || vec![(*operator, position)],
                |argument| {
                    argument
                        .parameters
                        .iter()
                        .map(|id| (*id, position))
                        .collect()
                },
            )
        };
        for ((operator, position), contribution) in &dependencies.inputs {
            let destinations = if let Some(usage) = signature(operator, *position) {
                let limit = usage.maximum;
                if contribution.level > limit {
                    return Err(level_error(
                        &format!(
                            "operator argument of `{}` cannot accept level {} at position {}",
                            application.name,
                            contribution.level,
                            position + 1
                        ),
                        application.place,
                    ));
                }
                for parameter in &contribution.parameters {
                    let maximum = if let Some(index) =
                        formals.iter().position(|identity| identity == parameter)
                    {
                        if usage.non_leibniz {
                            non_leibniz_arguments.insert(index);
                        }
                        &mut most[index]
                    } else {
                        if usage.non_leibniz {
                            non_leibniz.insert(*parameter);
                        }
                        constraints.entry(*parameter).or_insert(limit)
                    };
                    *maximum = (*maximum).min(limit);
                }
                usage.inputs.clone()
            } else {
                unresolved(operator, *position)
            };
            if !destinations.is_empty() {
                let input = contribution.substituted(&actual);
                input.forward(destinations, &mut deferred.dependencies().inputs);
            }
        }
        for ((operator, position), contribution) in &dependencies.operands {
            let destinations = if let Some(usage) = signature(operator, *position) {
                if usage.weighted {
                    included.include(contribution.level, &contribution.parameters);
                }
                usage.operands.clone()
            } else {
                unresolved(operator, *position)
            };
            if !destinations.is_empty() {
                let input = contribution.substituted(&actual);
                input.forward(destinations, &mut deferred.dependencies().operands);
                deferred.level = deferred.level.max(input.level);
                deferred.parameters.extend(input.parameters);
            }
        }
        let weights = formals
            .iter()
            .map(|parameter| included.parameters.remove(parameter))
            .collect();
        Ok(Some(Self {
            non_leibniz,
            non_leibniz_arguments,
            level: included.level,
            weights,
            parameters: included.parameters,
            most,
            constraints,
            dependencies: None,
        }))
    }

    pub(crate) fn as_argument(&self) -> Levels {
        self.qualified_argument(&[])
    }

    pub(crate) fn qualified_argument(&self, prefix: &[usize]) -> Levels {
        let mut signature = Vec::new();
        for parameter in prefix {
            signature.push(ArgumentUse {
                non_leibniz: self.non_leibniz.contains(parameter),
                weighted: self.parameters.contains(parameter),
                maximum: self
                    .constraints
                    .get(parameter)
                    .copied()
                    .unwrap_or(TEMPORAL_LEVEL),
                ..ArgumentUse::default()
            });
        }
        signature.extend(self.weights.iter().zip(&self.most).enumerate().map(
            |(index, (&weighted, &maximum))| ArgumentUse {
                non_leibniz: self.non_leibniz_arguments.contains(&index),
                weighted,
                maximum,
                ..ArgumentUse::default()
            },
        ));
        let mut result = Levels {
            level: self.level,
            non_leibniz: self.non_leibniz.clone(),
            parameters: self.parameters.clone(),
            constraints: self.constraints.clone(),
            ..Levels::default()
        };
        if let Some((formals, dependencies)) = self.dependencies.as_deref() {
            for (identity, usage) in prefix.iter().chain(formals).zip(&mut signature) {
                usage.weighted = dependencies.unconditional.parameters.contains(identity);
                for (key, contribution) in &dependencies.inputs {
                    if contribution.parameters.contains(identity) {
                        usage.inputs.push(*key);
                    }
                }
                for (key, contribution) in &dependencies.operands {
                    if contribution.parameters.contains(identity) {
                        usage.operands.push(*key);
                    }
                }
            }
            result.dependencies = Some(Box::new(dependencies.clone()));
            result.forget(formals);
        }
        result.forget(prefix);
        result.signature = Some(signature);
        result
    }

    pub(crate) fn instantiated(
        &self,
        identities: &[usize],
        arguments: &[Levels],
        name: &str,
        place: Place,
    ) -> Result<Self, Problem> {
        if identities.is_empty() {
            return Ok(self.clone());
        }
        let mut body = self.as_argument();
        if let Some((formals, dependencies)) = self.dependencies.as_deref() {
            body.dependencies = Some(Box::new(dependencies.clone()));
            for &index in &self.non_leibniz_arguments {
                body.non_leibniz.insert(formals[index]);
            }
            for ((identity, weighted), limit) in formals.iter().zip(&self.weights).zip(&self.most) {
                if *weighted {
                    body.parameters.insert(*identity);
                }
                body.constrain(*identity, *limit);
            }
            body.instantiate(identities, arguments, name, place)?;
            return Ok(Self::of_definition(&body, formals));
        }
        body.instantiate(identities, arguments, name, place)?;
        Ok(Self {
            level: body.level,
            non_leibniz: body.non_leibniz,
            parameters: body.parameters,
            constraints: body.constraints,
            ..self.clone()
        })
    }

    pub(crate) fn substituted(
        &self,
        substitution: &Substitution,
        name: &str,
        place: Place,
    ) -> Result<Self, Problem> {
        if self.dependencies.is_some() {
            return self.instantiated(
                &substitution.replaced.keys().copied().collect::<Vec<_>>(),
                &substitution.replaced.values().cloned().collect::<Vec<_>>(),
                name,
                place,
            );
        }
        let substituted = substitution.apply(&self.as_argument());
        Ok(Self {
            level: substituted.level,
            non_leibniz: substituted.non_leibniz,
            parameters: substituted.parameters,
            constraints: substituted.constraints,
            ..self.clone()
        })
    }
}

#[derive(Debug, Default)]
pub(crate) struct Substitution {
    pub(crate) replaced: BTreeMap<usize, Levels>,
    pub(crate) declared_levels: BTreeMap<usize, u8>,
    pub(crate) constant_module: bool,
}

impl Substitution {
    pub(crate) fn replace(&mut self, identity: usize, declared_level: u8, levels: Levels) {
        self.replaced.insert(identity, levels);
        self.declared_levels.insert(identity, declared_level);
    }

    fn parameter_set(&self, identity: usize) -> BTreeSet<usize> {
        match self.replaced.get(&identity) {
            Some(replacement) => replacement.parameters.clone(),
            None => BTreeSet::from([identity]),
        }
    }

    pub(crate) fn apply(&self, body: &Levels) -> Levels {
        let mut result = Levels {
            level: body.level,
            ..Levels::default()
        };
        for identity in &body.non_leibniz {
            if let Some(replacement) = self.replaced.get(identity) {
                result.mark_non_leibniz(replacement);
            } else {
                result.non_leibniz.insert(*identity);
            }
        }
        for identity in &body.parameters {
            if let Some(replacement) = self.replaced.get(identity) {
                result.join(replacement);
            } else {
                result.parameters.insert(*identity);
            }
        }
        for (identity, most) in &body.constraints {
            if let Some(replacement) = self.replaced.get(identity) {
                result.add_constraints(replacement);
            }
            let mut most = *most;
            if !self.constant_module
                && let Some(declared) = self.declared_levels.get(identity)
            {
                most = *declared;
            }
            for replacement in self.parameter_set(*identity) {
                result.constrain(replacement, most);
            }
        }
        result
    }
}

pub(crate) fn level_error(message: &str, place: Place) -> Problem {
    Problem::at(format!("level error: {message}"), place)
}

pub(crate) struct Application<'operands> {
    pub(crate) name: &'operands str,
    pub(crate) operands: &'operands [Levels],
    pub(crate) ranges: &'operands [Levels],
    pub(crate) bound: &'operands [usize],
    pub(crate) place: Place,
}

pub(crate) fn apply(
    operator: &OperatorLevels,
    application: &Application<'_>,
) -> Result<Levels, Problem> {
    let mut deferred = Levels::default();
    let specialized = operator.specialized(application, &mut deferred)?;
    let operator = specialized.as_ref().unwrap_or(operator);
    for (index, operand) in application.operands.iter().enumerate() {
        let most = operator.most.get(index).copied().unwrap_or(TEMPORAL_LEVEL);
        if operand.level > most {
            return Err(level_error(
                &format!(
                    "argument {} of `{}` may have level {most} at most, and has level {}",
                    index + 1,
                    application.name,
                    operand.level
                ),
                application.place,
            ));
        }
    }
    for range in application.ranges {
        if range.level > ACTION_LEVEL {
            return Err(level_error(
                &format!("a bound of `{}` is a temporal formula", application.name),
                application.place,
            ));
        }
    }
    let mut result = Levels {
        signature: None,
        dependencies: None,
        non_leibniz: operator.non_leibniz.clone(),
        level: operator.level,
        parameters: operator.parameters.clone(),
        constraints: operator.constraints.clone(),
    };
    for (index, operand) in application.operands.iter().enumerate() {
        if operator.non_leibniz_arguments.contains(&index) {
            result.mark_non_leibniz(operand);
        }
        let weighted = operator.weights.get(index).copied().unwrap_or(true);
        if weighted {
            result.join(operand);
        } else {
            result.add_constraints(operand);
        }
    }
    result.join(&deferred);
    for range in application.ranges {
        result.join(range);
    }
    result.forget(application.bound);
    for (index, operand) in application.operands.iter().enumerate() {
        let most = operator.most.get(index).copied().unwrap_or(TEMPORAL_LEVEL);
        for identity in &operand.parameters {
            if !application.bound.contains(identity) {
                result.constrain(*identity, most);
            }
        }
    }
    Ok(result)
}

pub(crate) fn apply_parameter(identity: usize, level: u8, operands: &[Levels]) -> Levels {
    let mut result = Levels::of_parameter(identity, level);
    for (position, operand) in operands.iter().enumerate() {
        result
            .dependencies()
            .inputs
            .entry((identity, position))
            .or_default()
            .include(operand.level, &operand.parameters);
        result
            .dependencies()
            .operands
            .entry((identity, position))
            .or_default()
            .include(operand.level, &operand.parameters);
        result.level = result.level.max(operand.level);
        result.parameters.extend(&operand.parameters);
        result.add_constraints(operand);
    }
    result
}

pub(crate) fn built_in_operator(name: &str, operands: usize) -> Option<OperatorLevels> {
    let all_weighted = [true, true];
    let none_weighted = [false, false];
    let operator = match name {
        "TRUE" | "FALSE" | "BOOLEAN" | "STRING" => OperatorLevels::built_in(0, &[], &[]),
        "=" | "/=" | "\\in" | "\\notin" | "\\subseteq" | "\\" | "\\cup" | "\\cap" | "$Field" => {
            OperatorLevels::built_in(0, &[2, 2], &all_weighted)
        }
        "'" | "UNCHANGED" => OperatorLevels::built_in(2, &[1], &[false]),
        "~" => OperatorLevels::built_in(0, &[3], &[true]),
        "/\\" | "\\/" | "=>" | "<=>" => OperatorLevels::built_in(0, &[3, 3], &all_weighted),
        "SUBSET" | "UNION" | "DOMAIN" => OperatorLevels::built_in(0, &[2], &[true]),
        "~>" | "-+->" => OperatorLevels::built_in(3, &[3, 3], &none_weighted),
        "[]" | "<>" | "$TemporalQuantified" => OperatorLevels::built_in(3, &[3], &[false]),
        "ENABLED" => OperatorLevels::built_in(1, &[2], &[false]),
        "\\cdot" => OperatorLevels::built_in(2, &[2, 2], &none_weighted),
        "$Square" | "$Angle" => OperatorLevels::built_in(2, &[2, 1], &none_weighted),
        "$Fair" => OperatorLevels::built_in(3, &[1, 2], &none_weighted),
        "$If" => OperatorLevels::built_in(0, &[3, 3, 3], &[true, true, true]),
        "$Bullets" | "$Case" | "$Quantified" | "$Function" | "$Record" => {
            OperatorLevels::repeated(0, 3, operands)
        }
        "$Product" | "$Choose" | "$Except" | "$Tuple" | "$SetOf" | "$Image" | "$Functions"
        | "$Records" | "$Filter" | "$Apply" => OperatorLevels::repeated(0, 2, operands),
        _ => return None,
    };
    Some(operator)
}
