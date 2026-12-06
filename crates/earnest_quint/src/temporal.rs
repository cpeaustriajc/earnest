use crate::code;
use crate::json::{Definition, Entry, Expression as Quint, Parameter};
use crate::reach::definitions_reached;
use crate::reader::{Choice, Path, Read, Reader, Refusal, all_of, constant, reads_state};
use earnest_ir::{
    Action, Alone, Eventually, Expression, FairStep, Fairness, Input, Operator, Pick, Rule, truth,
};
use earnest_value::Value;
use std::collections::HashMap;

const PROPERTIES: &str = "q::temporalProps";
const DECLARED_ON: u32 = 1;
const TEMPORAL: [&str; 9] = [
    "always",
    "eventually",
    "leadsTo",
    "weakFair",
    "strongFair",
    "next",
    "orKeep",
    "mustChange",
    "enabled",
];
const MOST_ITEMS: usize = 1000;
const INFIX: [(&str, &str); 15] = [
    ("iadd", "+"),
    ("isub", "-"),
    ("imul", "*"),
    ("idiv", "/"),
    ("imod", "%"),
    ("ipow", "^"),
    ("eq", "=="),
    ("neq", "!="),
    ("ilt", "<"),
    ("ilte", "<="),
    ("igt", ">"),
    ("igte", ">="),
    ("and", "and"),
    ("or", "or"),
    ("implies", "implies"),
];
const ONLY_WEAK_FAIRNESS: &str = "only `weakFair(A, vars)` is read as fairness";

pub(crate) struct Temporal {
    pub(crate) eventually: Vec<Eventually>,
    pub(crate) rules: Vec<Rule>,
    pub(crate) fair_steps: Vec<FairStep>,
}

type Named<'a> = Vec<(usize, &'a str)>;

enum Fair<'a> {
    Step,
    Actions {
        definition: &'a Definition,
        given: Vec<Value>,
        part: Vec<(usize, Vec<(usize, Value)>)>,
    },
}

pub(crate) struct Step<'s> {
    pub(crate) definitions: Vec<u64>,
    pub(crate) parts: &'s HashMap<String, Vec<usize>>,
    pub(crate) fields: &'s [String],
    pub(crate) paths: &'s [Path],
    pub(crate) starts: &'s [Vec<Value>],
}

enum Goal {
    Reaches {
        after: Option<Expression>,
        reaches: Expression,
    },
    Always(Expression),
    Initially(Expression),
}

struct Properties<'r, 'a> {
    reader: &'r mut Reader<'a>,
    table: &'a HashMap<String, Entry>,
    definitions: &'r HashMap<u64, &'a Definition>,
    fair_steps: Vec<FairStep>,
}

fn conjuncts(expression: &Quint) -> &[Quint] {
    match expression {
        Quint::App {
            opcode, arguments, ..
        } if opcode == "and" => arguments,
        other => std::slice::from_ref(other),
    }
}

fn written(expression: &Quint) -> String {
    match expression {
        Quint::Name { name, .. } => name.clone(),
        Quint::Int { value } => value.to_string(),
        Quint::Bool { value } => value.to_string(),
        Quint::Str { value } => format!("\"{value}\""),
        Quint::App {
            opcode, arguments, ..
        } => {
            let each: Vec<String> = arguments
                .iter()
                .map(|argument| match argument {
                    Quint::App {
                        opcode, arguments, ..
                    } if arguments.len() == 2 && INFIX.iter().any(|(name, _)| name == opcode) => {
                        format!("({})", written(argument))
                    }
                    _ => written(argument),
                })
                .collect();
            let sign = INFIX
                .iter()
                .find(|(name, _)| name == opcode)
                .map(|(_, sign)| *sign);
            match (opcode.as_str(), sign, arguments.as_slice(), each.as_slice()) {
                (_, Some(sign), [_, _], [left, right]) => format!("{left} {sign} {right}"),
                ("item", _, [_, Quint::Int { value }], [tuple, _]) => format!("{tuple}._{value}"),
                ("field", _, [_, Quint::Str { value }], [record, _]) => format!("{record}.{value}"),
                ("Tup", _, _, _) => format!("({})", each.join(", ")),
                ("Rec", _, _, _) => {
                    let fields: Vec<String> = each
                        .chunks(2)
                        .map(|pair| match pair {
                            [key, value] => format!("{}: {value}", key.trim_matches('"')),
                            _ => pair.join(""),
                        })
                        .collect();
                    format!("{{ {} }}", fields.join(", "))
                }
                ("iuminus", _, _, [inner]) => format!("-{inner}"),
                ("not", _, _, [inner]) => format!("not({inner})"),
                (_, _, _, [first, rest @ ..]) if opcode.starts_with(char::is_lowercase) => {
                    format!("{first}.{opcode}({})", rest.join(", "))
                }
                _ => format!("{opcode}({})", each.join(", ")),
            }
        }
        Quint::Lambda { .. } | Quint::Let { .. } => "…".to_owned(),
    }
}

fn property_says(name: &str, number: usize, of: usize) -> String {
    if of < 2 {
        return format!("Quint temporal property `{name}`");
    }
    format!("part {number} of {of} of the Quint temporal property `{name}`")
}

fn numbered(name: &str, number: usize) -> String {
    if number < 2 {
        return name.to_owned();
    }
    format!("{name}#{number}")
}

impl<'a> Properties<'_, 'a> {
    fn definition_of(&self, id: u64) -> Option<&'a Definition> {
        let entry = self.table.get(&id.to_string())?;
        if entry.kind != "def" {
            return None;
        }
        self.definitions.get(&entry.id).copied()
    }

    fn temporal_definition(&self, expression: &Quint) -> Option<&'a Definition> {
        let Quint::Name { id, .. } = expression else {
            return None;
        };
        self.definition_of(*id).filter(|definition| {
            definition.qualifier == "temporal"
                && !matches!(definition.expression, Quint::Lambda { .. })
        })
    }

    fn unfolded<'e>(&self, expression: &'e Quint) -> &'e Quint
    where
        'a: 'e,
    {
        match self.temporal_definition(expression) {
            Some(definition) => self.unfolded(&definition.expression),
            None => expression,
        }
    }

    fn first_temporal(&self, expression: &Quint, depth: usize) -> Option<String> {
        if depth > self.definitions.len() {
            return None;
        }
        match expression {
            Quint::App {
                id,
                opcode,
                arguments,
            } => {
                if TEMPORAL.contains(&opcode.as_str()) {
                    return Some(opcode.clone());
                }
                let called = self.definition_of(*id).and_then(|definition| {
                    self.first_temporal(&definition.expression, depth.saturating_add(1))
                });
                called.or_else(|| {
                    arguments
                        .iter()
                        .find_map(|each| self.first_temporal(each, depth))
                })
            }
            Quint::Name { id, .. } => self.definition_of(*id).and_then(|definition| {
                self.first_temporal(&definition.expression, depth.saturating_add(1))
            }),
            Quint::Lambda { expression, .. } => self.first_temporal(expression, depth),
            Quint::Let { opdef, expression } => self
                .first_temporal(&opdef.expression, depth)
                .or_else(|| self.first_temporal(expression, depth)),
            Quint::Int { .. } | Quint::Bool { .. } | Quint::Str { .. } => None,
        }
    }

    fn state(&mut self, expression: &'a Quint, around: &str) -> Read<Expression> {
        if let Some(inner) = self.first_temporal(expression, 0) {
            let why = match (around, inner.as_str()) {
                ("eventually", "always") => {
                    "`eventually(always(…))` is not read: the checker finds runs that reach a \
                     state, not runs that stay"
                        .to_owned()
                }
                _ => format!(
                    "a temporal operator inside `{around}` is not read: only `eventually(P)`, \
                     `always(P)`, `always(eventually(P))` and leads-to over state conditions are"
                ),
            };
            return self.reader.refuse(&format!("`{inner}`"), &why);
        }
        self.reader.pure(expression)
    }

    fn property(
        &mut self,
        expression: &'a Quint,
        step: &Step<'_>,
        fair: Option<&Fairness>,
        parts: &mut Vec<(Fairness, Goal)>,
    ) -> Read<()> {
        let expression = self.unfolded(expression);
        if let Quint::App {
            opcode, arguments, ..
        } = expression
        {
            match (opcode.as_str(), arguments.as_slice()) {
                ("and", _) => {
                    for each in arguments {
                        self.property(each, step, fair, parts)?;
                    }
                    return Ok(());
                }
                ("implies", [given, goals]) if self.is_fairness(given) => {
                    let mut fairness = fair.cloned().unwrap_or_default();
                    self.fairness(given, step, &mut fairness)?;
                    return self.property(goals, step, Some(&fairness), parts);
                }
                ("implies", [given, goals])
                    if self.first_temporal(given, 0).is_none()
                        && self.first_temporal(goals, 0).is_some() =>
                {
                    if self.holds_at_the_start(given, step)? {
                        return self.property(goals, step, fair, parts);
                    }
                    return Ok(());
                }
                (
                    "forall",
                    [
                        set,
                        Quint::Lambda {
                            parameters,
                            expression: body,
                        },
                    ],
                ) if self.first_temporal(body, 0).is_some() => {
                    if let Some(items) = self.items_of(set, parameters)? {
                        for (id, item) in items {
                            let was = self.reader.hold(id, Expression::Const(item));
                            let read = self.property(body, step, fair, parts);
                            self.reader.release(id, was);
                            read?;
                        }
                        return Ok(());
                    }
                }
                _ => {}
            }
        }
        let goal = self.goal(expression)?;
        parts.push((fair.cloned().unwrap_or_default(), goal));
        Ok(())
    }

    fn holds_at_the_start(&mut self, given: &'a Quint, step: &Step<'_>) -> Read<bool> {
        let condition = self.reader.pure(given)?;
        let mut found = Vec::with_capacity(step.starts.len());
        for state in step.starts {
            let mut frame = crate::frame(state, self.reader.slots);
            match truth(&condition, &mut frame) {
                Ok(holds) => found.push(holds),
                Err(fault) => {
                    return self.reader.refuse(
                        "`implies`",
                        &format!(
                            "the condition before `implies`, judged in the start states as TLC \
                             judges it, {}",
                            fault.describe()
                        ),
                    );
                }
            }
        }
        if found.iter().all(|holds| *holds) {
            return Ok(true);
        }
        if found.iter().all(|holds| !*holds) {
            return Ok(false);
        }
        let what = written(given);
        self.reader.refuse(
            "`implies`",
            &format!(
                "`{what}` before `implies` is judged in the start states only, as TLC judges it, \
                 and it holds in some start states and not in others, which the checker does not \
                 read: write `always(({what}) implies eventually(…))` to judge it in every \
                 state, or give `init` the start states it is about"
            ),
        )
    }

    fn items_of(
        &mut self,
        set: &'a Quint,
        parameters: &[Parameter],
    ) -> Read<Option<Vec<(u64, Value)>>> {
        let [parameter] = parameters else {
            return Ok(None);
        };
        let read = self.reader.pure(set)?;
        let Some(Value::Set(items)) = constant(&read, self.reader.slots)? else {
            return Ok(None);
        };
        if items.len() > MOST_ITEMS {
            return self.reader.refuse(
                "`forall`",
                &format!(
                    "a `forall` over more than {MOST_ITEMS} items in a temporal property, more \
                     than the checker reads as one property each"
                ),
            );
        }
        Ok(Some(
            items
                .iter()
                .map(|item| (parameter.id, item.clone()))
                .collect(),
        ))
    }

    fn is_fairness(&self, expression: &Quint) -> bool {
        match self.unfolded(expression) {
            Quint::App {
                opcode, arguments, ..
            } => match (opcode.as_str(), arguments.as_slice()) {
                ("weakFair" | "strongFair", _) => true,
                ("and", _) => {
                    !arguments.is_empty() && arguments.iter().all(|each| self.is_fairness(each))
                }
                ("forall" | "exists", [_, Quint::Lambda { expression, .. }]) => {
                    self.is_fairness(expression)
                }
                _ => false,
            },
            _ => false,
        }
    }

    fn fairness(
        &mut self,
        expression: &'a Quint,
        step: &Step<'_>,
        fairness: &mut Fairness,
    ) -> Read<()> {
        let Quint::App {
            opcode, arguments, ..
        } = self.unfolded(expression)
        else {
            return self.reader.refuse("fairness", ONLY_WEAK_FAIRNESS);
        };
        match (opcode.as_str(), arguments.as_slice()) {
            ("and", _) => {
                for each in arguments {
                    self.fairness(each, step, fairness)?;
                }
                return Ok(());
            }
            (
                "forall",
                [
                    set,
                    Quint::Lambda {
                        parameters,
                        expression: body,
                    },
                ],
            ) => {
                let Some(items) = self.items_of(set, parameters)? else {
                    return self.reader.refuse(
                        "`forall`",
                        "fairness under a `forall` over a set that changes with the state is \
                         not read: the set must have a value without the state",
                    );
                };
                for (id, item) in items {
                    let was = self.reader.hold(id, Expression::Const(item));
                    let read = self.fairness(body, step, fairness);
                    self.reader.release(id, was);
                    read?;
                }
                return Ok(());
            }
            ("exists", _) => {
                return self.reader.refuse(
                    "`exists`",
                    "fairness under `exists` is not read: a run must then be fair to one item \
                     the run does not name. Write `forall`, or the fairness of each item",
                );
            }
            ("weakFair", _) => {}
            _ => {
                return self.reader.refuse(
                    &format!("`{opcode}`"),
                    &format!("{ONLY_WEAK_FAIRNESS}, not strong fairness"),
                );
            }
        }
        let [action, vars] = arguments.as_slice() else {
            return self.reader.refuse("`weakFair`", ONLY_WEAK_FAIRNESS);
        };
        let (listed, over) = self.variables_of(vars, step.fields)?;
        let part = match self.fair_part(action, step)? {
            Fair::Step if over.is_empty() => {
                fairness.step = true;
                return Ok(());
            }
            Fair::Step => (0..step.paths.len())
                .map(|action| FairStep {
                    action,
                    inputs: Vec::new(),
                    over: over.clone(),
                    alone: None,
                })
                .collect(),
            Fair::Actions {
                definition,
                given,
                part,
            } => {
                let paths = self.assigns_every_variable(definition, &given, &listed)?;
                vec![FairStep {
                    action: part.first().map_or(0, |(action, _)| *action),
                    inputs: Vec::new(),
                    over,
                    alone: Some(self.alone(definition, &given, &paths, step.fields.len())),
                }]
            }
        };
        let actions = step.paths.len();
        let part: Vec<usize> = part
            .into_iter()
            .map(|wanted| self.fair_step(wanted, actions))
            .collect();
        if !fairness.actions.contains(&part) {
            fairness.actions.push(part);
        }
        Ok(())
    }

    fn fair_step(&mut self, wanted: FairStep, actions: usize) -> usize {
        let known = self.fair_steps.iter().position(|known| *known == wanted);
        let position = known.unwrap_or_else(|| {
            self.fair_steps.push(wanted);
            self.fair_steps.len().saturating_sub(1)
        });
        actions.saturating_add(position)
    }

    fn named_value(&self, expression: &'a Quint) -> &'a Quint {
        let mut found = expression;
        for _ in 0..=self.definitions.len() {
            let Quint::Name { id, .. } = found else {
                break;
            };
            match self.definition_of(*id) {
                Some(definition)
                    if definition.qualifier != "action"
                        && !matches!(definition.expression, Quint::Lambda { .. }) =>
                {
                    found = &definition.expression;
                }
                _ => break,
            }
        }
        found
    }

    fn variables_of(
        &mut self,
        vars: &'a Quint,
        fields: &[String],
    ) -> Read<(Named<'a>, Vec<usize>)> {
        let mut named = Vec::new();
        self.mentioned(vars, &mut named, 0)?;
        let mut over: Vec<usize> = Vec::with_capacity(named.len());
        for (position, _) in &named {
            if !over.contains(position) {
                over.push(*position);
            }
        }
        if over.len() == fields.len() {
            over.clear();
        }
        Ok((named, over))
    }

    fn mentioned(
        &mut self,
        expression: &'a Quint,
        named: &mut Vec<(usize, &'a str)>,
        depth: usize,
    ) -> Read<()> {
        let expression = self.named_value(expression);
        let parts: &'a [Quint] = match expression {
            Quint::App {
                opcode, arguments, ..
            } => match (opcode.as_str(), arguments.as_slice()) {
                ("Tup" | "List", _) | ("Set", [_]) => arguments,
                ("Rec", _) => {
                    for value in arguments.iter().skip(1).step_by(2) {
                        self.mentioned(value, named, depth.saturating_add(1))?;
                    }
                    return Ok(());
                }
                _ => return self.not_one_to_one(expression),
            },
            Quint::Name { name, .. } => {
                if let Ok(Expression::Field(position)) = self.reader.pure(expression) {
                    named.push((position, name.as_str()));
                    return Ok(());
                }
                return self.not_one_to_one(expression);
            }
            _ => return self.not_one_to_one(expression),
        };
        if depth > self.definitions.len() {
            return self.not_one_to_one(expression);
        }
        for each in parts {
            self.mentioned(each, named, depth.saturating_add(1))?;
        }
        Ok(())
    }

    fn not_one_to_one<T>(&mut self, over: &Quint) -> Read<T> {
        let what = written(over);
        self.reader.refuse(
            "`weakFair`",
            &format!(
                "fairness over `{what}`, which is not the state variables and can stay the same \
                 while one of them changes, is not read: write `weakFair(A, vars)` with `vars` \
                 a tuple of the variables, such as `(x, y)`, or a `val` that is one"
            ),
        )
    }

    fn alone(
        &self,
        definition: &Definition,
        given: &[Value],
        paths: &[Path],
        fields: usize,
    ) -> Alone {
        let shown: Vec<String> = given
            .iter()
            .map(|value| self.reader.symbols.show(value))
            .collect();
        let mut picks = Vec::new();
        let actions = paths
            .iter()
            .enumerate()
            .map(|(position, path)| {
                let mut updates = vec![None; fields];
                for (field, expression) in &path.assigns {
                    if let Some(slot @ None) = updates.get_mut(*field) {
                        *slot = Some(code(expression.clone()));
                    }
                }
                for (input, choice) in path.choices.iter().enumerate() {
                    if let Some(from) = &choice.from {
                        picks.push(Pick {
                            script: None,
                            action: position,
                            input,
                            from: code(from.clone()),
                        });
                    }
                }
                Action {
                    id: definition.name.clone(),
                    label: definition.name.clone(),
                    line: DECLARED_ON,
                    inputs: path
                        .choices
                        .iter()
                        .map(|choice| Input {
                            name: choice.name.clone(),
                            slot: choice.slot,
                            domain: choice.domain.clone(),
                            values: choice.values.clone(),
                        })
                        .collect(),
                    guard: code(all_of(path.guards.clone())),
                    updates,
                    slots: self.reader.slots,
                }
            })
            .collect();
        Alone {
            named: format!("{}({})", definition.name, shown.join(", ")),
            actions,
            picks,
        }
    }

    fn assigns_every_variable(
        &mut self,
        definition: &'a Definition,
        given: &[Value],
        listed: &[(usize, &str)],
    ) -> Read<Vec<Path>> {
        let name = &definition.name;
        let paths = match &definition.expression {
            Quint::Lambda {
                parameters,
                expression,
            } => {
                let values = parameters
                    .iter()
                    .zip(given)
                    .map(|(parameter, value)| (parameter.id, Expression::Const(value.clone())))
                    .collect();
                self.reader
                    .with_values(values, |reader| reader.paths(expression))?
            }
            other => self.reader.paths(other)?,
        };
        for path in &paths {
            let open = listed
                .iter()
                .find(|(position, _)| path.assigns.iter().all(|(given, _)| given != position));
            if let Some((_, variable)) = open {
                let (name, variable) = (self.reader.short(name), self.reader.short(variable));
                return self.reader.refuse(
                    "`weakFair`",
                    &format!(
                        "`weakFair({name}, …)`, where `{name}` alone does not give `{variable}'`, \
                         is not read: Quint's TLC runs stop on such a formula. Make `{name}` \
                         assign every variable the fairness names, or make the whole step fair"
                    ),
                );
            }
        }
        Ok(paths)
    }

    fn fair_part(&mut self, action: &'a Quint, step: &Step<'_>) -> Read<Fair<'a>> {
        let (id, name, arguments): (u64, &str, &'a [Quint]) = match action {
            Quint::Name { id, name } => (*id, name, &[]),
            Quint::App {
                id,
                opcode,
                arguments,
            } => (*id, opcode, arguments),
            _ => {
                return self.reader.refuse(
                    "`weakFair`",
                    "fairness of something that is not the step or one of its top-level \
                     actions: name the step or one of its actions, given its arguments",
                );
            }
        };
        let Some(definition) = self.definition_of(id) else {
            return self.reader.refuse(
                &format!("`{name}`"),
                "fairness of something that is not the step or one of its top-level actions",
            );
        };
        if step.definitions.contains(&definition.id) && arguments.is_empty() {
            return Ok(Fair::Step);
        }
        let takes = match &definition.expression {
            Quint::Lambda { parameters, .. } => parameters.len(),
            _ => 0,
        };
        if takes != arguments.len() {
            return self.reader.refuse(
                &format!("`{name}`"),
                "fairness of an action that takes arguments, without them, is not read: give \
                 it its arguments, as `weakFair(A(c), vars)`",
            );
        }
        let mut given = Vec::with_capacity(arguments.len());
        for argument in arguments {
            let read = self.reader.pure(argument)?;
            let Some(value) = constant(&read, self.reader.slots)? else {
                return self.reader.refuse(
                    &format!("`{name}`"),
                    "fairness of an action given an argument that changes with the state is \
                     not read: give it values that do not, such as a constant or an item of a \
                     `forall` over a set that does not change",
                );
            };
            given.push(value);
        }
        let Some(paths) = step.parts.get(&definition.name) else {
            if self.step_reaches(definition, step) {
                return Ok(Fair::Actions {
                    definition,
                    given,
                    part: Vec::new(),
                });
            }
            return self.reader.refuse(
                &format!("`{name}`"),
                "fairness of something that is not the step or one of its top-level actions",
            );
        };
        let mut part = Vec::with_capacity(paths.len());
        for position in paths {
            let Some(path) = step.paths.get(*position) else {
                continue;
            };
            for inputs in self.inputs_of(path, &given, name)? {
                part.push((*position, inputs));
            }
        }
        if part.is_empty() && !paths.is_empty() {
            let short = self.reader.short(name);
            let empty = paths
                .iter()
                .filter_map(|position| step.paths.get(*position))
                .flat_map(|path| &path.choices)
                .find(|choice| choice.from.is_none() && choice.values.is_empty())
                .map_or_else(String::new, |choice| {
                    format!(
                        ". Here the step picks `{}` from a set that is empty",
                        self.reader.short(&choice.name)
                    )
                });
            return self.reader.refuse(
                &format!("`{short}`"),
                &format!(
                    "fairness of `{short}` given arguments the step never gives it is not read: \
                     TLC holds such a step possible where the step never takes it{empty}"
                ),
            );
        }
        Ok(Fair::Actions {
            definition,
            given,
            part,
        })
    }

    fn step_reaches(&self, definition: &Definition, step: &Step<'_>) -> bool {
        let roots: Vec<&Quint> = step
            .definitions
            .iter()
            .filter_map(|id| self.definitions.get(id))
            .map(|each| &each.expression)
            .collect();
        definitions_reached(self.table, self.definitions, &roots).contains(&definition.id)
    }

    fn inputs_of(
        &mut self,
        path: &Path,
        given: &[Value],
        name: &str,
    ) -> Read<Vec<Vec<(usize, Value)>>> {
        let mut allowed: Vec<(usize, Vec<Value>)> = Vec::new();
        for (at, value) in given.iter().enumerate() {
            let passed = path.given.get(at).cloned().flatten();
            let picked = passed.as_ref().and_then(|expression| {
                path.choices
                    .iter()
                    .enumerate()
                    .find(|(_, choice)| !reads_state(expression, &[choice.slot]))
                    .filter(|_| reads_state(expression, &[]))
            });
            if let (Some(expression), Some((input, choice))) = (&passed, picked) {
                let values = self.picked_giving(expression, choice, value, name)?;
                match allowed.iter_mut().find(|(each, _)| *each == input) {
                    Some((_, known)) => known.retain(|each| values.contains(each)),
                    None => allowed.push((input, values)),
                }
                continue;
            }
            match passed.map(|expression| constant(&expression, self.reader.slots)) {
                Some(Ok(Some(fixed))) if fixed == *value => {}
                Some(Ok(Some(_))) => return Ok(Vec::new()),
                _ => {
                    return self.reader.refuse(
                        &format!("`{name}`"),
                        &format!(
                            "fairness of `{name}` given arguments is read only where the step \
                             calls `{name}` with a `nondet` it picks from a set that does not \
                             change, a part of one (`p._1`, `p.who`) or a value that does not \
                             change, so that its steps can be told apart"
                        ),
                    );
                }
            }
        }
        allowed.sort_by_key(|(input, _)| *input);
        let mut combinations: Vec<Vec<(usize, Value)>> = vec![Vec::new()];
        for (input, values) in allowed {
            let grown = combinations.len().saturating_mul(values.len());
            if grown > MOST_ITEMS {
                return self.reader.refuse(
                    &format!("`{name}`"),
                    &format!(
                        "fairness of `{name}` that more than {MOST_ITEMS} picks of the step \
                         give is not read"
                    ),
                );
            }
            let mut next = Vec::with_capacity(grown);
            for known in &combinations {
                for value in &values {
                    let mut one = known.clone();
                    one.push((input, value.clone()));
                    next.push(one);
                }
            }
            combinations = next;
        }
        Ok(combinations)
    }

    fn picked_giving(
        &mut self,
        passed: &Expression,
        choice: &Choice,
        value: &Value,
        name: &str,
    ) -> Read<Vec<Value>> {
        if choice.from.is_some() {
            return self.reader.refuse(
                &format!("`{name}`"),
                &format!(
                    "fairness of `{name}` given an argument the step picks from a set that \
                     changes with the state is not read: pick `{}` from a set that does not \
                     change",
                    choice.name
                ),
            );
        }
        if *passed == Expression::Local(choice.slot) {
            if !choice.values.contains(value) {
                return self.reader.refuse(
                    &format!("`{name}`"),
                    &format!(
                        "fairness of `{name}` given a value the step never picks for `{}` is \
                         not read: TLC holds such a step possible where the step never takes it",
                        choice.name
                    ),
                );
            }
            return Ok(vec![value.clone()]);
        }
        let mut giving = Vec::new();
        for each in &choice.values {
            let bound = Expression::Bind {
                slot: choice.slot,
                value: Box::new(Expression::Const(each.clone())),
                body: Box::new(passed.clone()),
            };
            match constant(&bound, self.reader.slots) {
                Ok(Some(gives)) if gives == *value => giving.push(each.clone()),
                Ok(Some(_)) => {}
                _ => {
                    return self.reader.refuse(
                        &format!("`{name}`"),
                        &format!(
                            "fairness of `{name}` given an argument computed from `{}`, which the \
                             step picks, is read only where it is `{}` or a part of it (`{}._1`, \
                             `{}.field`)",
                            choice.name, choice.name, choice.name, choice.name
                        ),
                    );
                }
            }
        }
        Ok(giving)
    }

    fn goal(&mut self, each: &'a Quint) -> Read<Goal> {
        if self.first_temporal(each, 0).is_none() {
            return Ok(Goal::Initially(self.reader.pure(each)?));
        }
        let Quint::App {
            opcode, arguments, ..
        } = each
        else {
            return self.not_a_goal(each);
        };
        Ok(match (opcode.as_str(), arguments.as_slice()) {
            ("eventually", [reaches]) => Goal::Reaches {
                after: None,
                reaches: self.state(reaches, "eventually")?,
            },
            ("leadsTo", [after, reaches]) => Goal::Reaches {
                after: Some(self.state(after, "leadsTo")?),
                reaches: self.state(reaches, "leadsTo")?,
            },
            ("always", [inner]) => self.always(inner)?,
            ("not", [inner]) => self.negated(each, inner)?,
            _ => return self.not_a_goal(each),
        })
    }

    fn always(&mut self, inner: &'a Quint) -> Read<Goal> {
        let inner = self.unfolded(inner);
        if let Quint::App {
            opcode, arguments, ..
        } = inner
        {
            match (opcode.as_str(), arguments.as_slice()) {
                ("eventually", [reaches]) => {
                    return Ok(Goal::Reaches {
                        after: Some(Expression::Const(Value::Bool(true))),
                        reaches: self.state(reaches, "eventually")?,
                    });
                }
                ("implies", [after, later]) => {
                    if let Quint::App {
                        opcode, arguments, ..
                    } = self.unfolded(later)
                        && opcode == "eventually"
                        && let [reaches] = arguments.as_slice()
                    {
                        return Ok(Goal::Reaches {
                            after: Some(self.state(after, "always")?),
                            reaches: self.state(reaches, "eventually")?,
                        });
                    }
                }
                _ => {}
            }
        }
        Ok(Goal::Always(self.state(inner, "always")?))
    }

    fn negated(&mut self, whole: &'a Quint, inner: &'a Quint) -> Read<Goal> {
        let not = |holds: Expression| Expression::Apply(Operator::Not, vec![holds]);
        if let Quint::App {
            opcode, arguments, ..
        } = self.unfolded(inner)
            && let [over] = arguments.as_slice()
            && self.first_temporal(over, 0).is_none()
        {
            match opcode.as_str() {
                "eventually" => return Ok(Goal::Always(not(self.reader.pure(over)?))),
                "always" => {
                    return Ok(Goal::Reaches {
                        after: None,
                        reaches: not(self.reader.pure(over)?),
                    });
                }
                _ => {}
            }
        }
        self.not_a_goal(whole)
    }

    fn not_a_goal<T>(&mut self, expression: &'a Quint) -> Read<T> {
        let opcode = match expression {
            Quint::App { opcode, .. } => opcode.as_str(),
            _ => "",
        };
        if let Some(inner) = self.first_temporal(expression, 0) {
            let why = if opcode == "implies" {
                "an `implies` whose left side is a temporal formula but not fairness, such as \
                 `eventually(P) implies …` or `(fair and eventually(P)) implies …`, is not read: \
                 the left side may be fairness (`weakFair(A, vars)`, an `and` or `forall` of \
                 fairness) or a condition on the start states. For \"once P, then Q\" write \
                 `always(P implies eventually(Q))` or `P.leadsTo(Q)`"
                    .to_owned()
            } else if matches!(opcode, "weakFair" | "strongFair") {
                format!(
                    "`{opcode}` alone, as a property or a part of an `and`, is not read: fairness \
                     is read only as what a property assumes, `weakFair(A, vars) implies \
                     eventually(P)`. As a property of its own TLC checks that every run is fair, \
                     which a run that stops while `A` is possible breaks"
                )
            } else if opcode == "not" {
                "a temporal operator under `not` is read only as `not(eventually(P))` or \
                 `not(always(P))` over a state condition `P`"
                    .to_owned()
            } else if TEMPORAL.contains(&opcode) {
                format!("`{opcode}` is not read in a temporal property")
            } else {
                format!("a temporal operator under `{opcode}` is not read")
            };
            return self.reader.refuse(&format!("`{inner}`"), &why);
        }
        self.reader.refuse(
            "a temporal property",
            "a condition outside `always` or `eventually`, which TLC judges in the start states \
             only, is not read",
        )
    }
}

pub(crate) fn temporal<'a>(
    reader: &mut Reader<'a>,
    table: &'a HashMap<String, Entry>,
    definitions: &HashMap<u64, &'a Definition>,
    step: &Step<'_>,
) -> Result<Temporal, Vec<Refusal>> {
    let mut read = Temporal {
        eventually: Vec::new(),
        rules: Vec::new(),
        fair_steps: Vec::new(),
    };
    let Some(listed) = definitions
        .values()
        .find(|definition| definition.name == PROPERTIES)
    else {
        return Ok(read);
    };
    let mut properties = Properties {
        reader,
        table,
        definitions,
        fair_steps: Vec::new(),
    };
    let mut refused = Vec::new();
    for conjunct in conjuncts(&listed.expression) {
        let Some(definition) = properties.temporal_definition(conjunct) else {
            properties.reader.unread.whole = true;
            PROPERTIES.clone_into(&mut properties.reader.within);
            refused.extend(
                properties
                    .reader
                    .refuse::<()>(
                        "a temporal property",
                        "a temporal property that is not the name of a definition",
                    )
                    .err(),
            );
            continue;
        };
        let name = &definition.name;
        if properties.reader.left.temporal.contains(name) {
            continue;
        }
        name.clone_into(&mut properties.reader.within);
        let mut parts = Vec::new();
        if let Err(refusal) = properties.property(&definition.expression, step, None, &mut parts) {
            refused.push(refusal);
            properties.reader.unread.temporal.push(name.clone());
            continue;
        }
        if parts.is_empty() {
            parts.push((
                Fairness::default(),
                Goal::Always(Expression::Const(Value::Bool(true))),
            ));
        }
        let slots = properties.reader.slots;
        let count = parts.len();
        for (index, (fair, goal)) in parts.into_iter().enumerate() {
            let number = index.saturating_add(1);
            let id = numbered(name, number);
            let says = property_says(name, number, count);
            match goal {
                Goal::Reaches { after, reaches } => read.eventually.push(Eventually {
                    id,
                    says,
                    line: DECLARED_ON,
                    after: after.map(code),
                    reaches: code(reaches),
                    slots,
                    fair: Some(fair),
                }),
                Goal::Initially(holds) => read.eventually.push(Eventually {
                    id,
                    says: format!("{says} in every start state"),
                    line: DECLARED_ON,
                    after: None,
                    reaches: code(holds),
                    slots,
                    fair: Some(Fairness::default()),
                }),
                Goal::Always(holds) => read.rules.push(Rule {
                    id,
                    says,
                    line: DECLARED_ON,
                    text: name.clone(),
                    holds: code(holds),
                    slots,
                }),
            }
        }
    }
    read.fair_steps = properties.fair_steps;
    if refused.is_empty() {
        Ok(read)
    } else {
        Err(refused)
    }
}

#[cfg(test)]
mod tests;
