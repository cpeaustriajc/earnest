use std::collections::{BTreeMap, BTreeSet};

use crate::{Place, Problem};

pub(crate) const CONSTANT_LEVEL: u8 = 0;
pub(crate) const STATE_LEVEL: u8 = 1;
pub(crate) const ACTION_LEVEL: u8 = 2;
pub(crate) const TEMPORAL_LEVEL: u8 = 3;

#[derive(Clone, Debug, Default)]
pub(crate) struct Levels {
    pub(crate) level: u8,
    pub(crate) parameters: BTreeSet<usize>,
    pub(crate) constraints: BTreeMap<usize, u8>,
}

impl Levels {
    pub(crate) fn of_parameter(identity: usize, level: u8) -> Self {
        Self {
            level,
            parameters: BTreeSet::from([identity]),
            constraints: BTreeMap::new(),
        }
    }

    pub(crate) fn constrain(&mut self, identity: usize, most: u8) {
        let constraint = self.constraints.entry(identity).or_insert(most);
        *constraint = (*constraint).min(most);
    }

    pub(crate) fn add_constraints(&mut self, other: &Self) {
        for (identity, most) in &other.constraints {
            self.constrain(*identity, *most);
        }
    }

    pub(crate) fn join(&mut self, other: &Self) {
        self.level = self.level.max(other.level);
        self.parameters.extend(other.parameters.iter().copied());
        self.add_constraints(other);
    }

    pub(crate) fn forget(&mut self, identities: &[usize]) {
        for identity in identities {
            self.parameters.remove(identity);
            self.constraints.remove(identity);
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct OperatorLevels {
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
            level: body.level,
            weights,
            most,
            parameters: remaining.parameters,
            constraints: remaining.constraints,
        }
    }

    pub(crate) fn as_argument(&self) -> Levels {
        Levels {
            level: self.level,
            parameters: self.parameters.clone(),
            constraints: self.constraints.clone(),
        }
    }

    pub(crate) fn substituted(&self, substitution: &Substitution) -> Self {
        let body = self.as_argument();
        let substituted = substitution.apply(&body);
        Self {
            level: substituted.level,
            weights: self.weights.clone(),
            most: self.most.clone(),
            parameters: substituted.parameters,
            constraints: substituted.constraints,
        }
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
        for identity in &body.parameters {
            if let Some(replacement) = self.replaced.get(identity) {
                result.level = result.level.max(replacement.level);
            }
            result.parameters.extend(self.parameter_set(*identity));
        }
        for (identity, most) in &body.constraints {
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
        level: operator.level,
        parameters: operator.parameters.clone(),
        constraints: operator.constraints.clone(),
    };
    for (index, operand) in application.operands.iter().enumerate() {
        let weighted = operator.weights.get(index).copied().unwrap_or(true);
        if weighted {
            result.level = result.level.max(operand.level);
            result.parameters.extend(operand.parameters.iter().copied());
        }
        result.add_constraints(operand);
    }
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
    for operand in operands {
        result.join(operand);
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
