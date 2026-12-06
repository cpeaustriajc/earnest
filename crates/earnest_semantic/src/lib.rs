//! The typed lowering: tree to checked model, where each primitive gets its meaning.
//!
//! [`lower`] takes one [`Draft`] from a reader and gives back a [`Model`] the search can run,
//! or every [`Problem`] that stops it: a name the file does not define, a primitive that does
//! not exist, a value of the wrong kind, a helper that calls itself, a starting value outside
//! its field, or a declaration with too many values to try.
//!
//! A draft's language decides two things. In a draft read from Rust every number is computed
//! in its integer type, and a result outside the type is a fault when the model runs; and an
//! optional value that would sit inside another optional value is a problem, because Rust
//! tells `Some(None)` from `None` and the model's values can't.

mod methods;
mod terms;
mod types;

use earnest_ast::{
    ActionBody, ActionDraft, ConditionDraft, Draft, EndDraft, EventuallyDraft, FieldDraft,
    HelperKind, LabelDraft, MOST_NESTING, RuleDraft, SetupDraft, Shape, ShapeKind, StepDraft,
    TOO_DEEP, TemplatePiece, Term, TermKind, WitnessDraft,
};
use earnest_diagnostics::{Place, Problem};
use earnest_ir::{
    Action, Code, End, Eventually, Expression, Field, Frame, Input, Label, Model, Piece, Played,
    Rule, Runs, Setup, View, Witness, eval,
};
use earnest_value::{Domain, IntType, MOST_VALUES_LISTED, Symbols, Value};
use std::collections::{BTreeMap, BTreeSet};
use types::{Binding, Scope, Type, Typed};

pub(crate) struct Stop;

type Lowering<T> = Result<T, Stop>;

struct Lowerer<'a> {
    draft: &'a Draft,
    symbols: Symbols,
    problems: Vec<Problem>,
    fields: Vec<(String, Type)>,
    in_flight: Vec<(Option<HelperKind>, String)>,
    depth: usize,
}

struct Shaped {
    domain: Domain,
    value_type: Type,
    start: Option<Value>,
}

/// Checks every name and kind in `draft` and gives the model the search runs.
///
/// Fields keep the draft's order, and so do actions, rules and ends. A field without a
/// starting value starts at every value it declares, or empty, free, idle or at zero for a
/// collection, lock, timer, request or retry. Every top-level constant is checked, also one
/// that nothing reads. A record literal is a value of a declared record when each field is,
/// so a field declared optional takes a plain value or `null`.
///
/// # Errors
///
/// Every problem found, each at the place of the term or declaration that caused it, in the
/// draft's file. With any problem there is no model: a partly understood model would be
/// checked against the wrong rules.
pub fn lower(draft: &Draft) -> Result<Model, Vec<Problem>> {
    let met = lowered(draft, Symbols::default())?;
    lowered(draft, met.symbols.alphabetical())
}

fn lowered(draft: &Draft, symbols: Symbols) -> Result<Model, Vec<Problem>> {
    let mut lowerer = Lowerer::reading(draft, symbols);
    let parts = lowerer.parts();
    lowerer.finish(parts)
}

/// Lowers `draft` as [`lower`] does, and with it the rules of `earlier`, an older version of
/// the same model, so that an old rule and a new one can be evaluated in the same state.
///
/// Each rule of `earlier` is read against the fields of `draft`, but with the constants and
/// the helper functions of `earlier`: a rule whose text did not change still differs when a
/// constant or a helper it uses did. The rules come back in the order of `earlier.rules`,
/// with `None` for a rule that can't be read against the fields of `draft`. They share the
/// model's symbols, so they are only meaningful together with the model returned here.
///
/// # Errors
///
/// The problems of `draft`, exactly as [`lower`] gives them. A problem in `earlier` is never
/// an error.
pub fn lower_with_earlier(
    draft: &Draft,
    earlier: &Draft,
) -> Result<(Model, Vec<Option<Rule>>), Vec<Problem>> {
    lower_with_earlier_parts(draft, earlier).map(|(model, parts)| (model, parts.rules))
}

/// The parts of an older draft, each lowered against the fields of a newer one by
/// [`lower_with_earlier_parts`], in the order of the older draft, with `None` for a part that
/// can't be read against the newer fields.
///
/// A witness's [`Witness::setup`] and each [`Played::action`] are positions in the older
/// draft's setups and actions, so compare them by the ids found there. Each [`Played::input`]
/// follows the inputs of the older draft's action, so compare it by those input names.
#[derive(Clone, Debug, Default)]
pub struct EarlierParts {
    /// The plain rules, in the order of the older draft's rules.
    pub rules: Vec<Option<Rule>>,
    /// The rules about runs, in the order of the older draft's.
    pub eventually: Vec<Option<Eventually>>,
    /// The witnesses, in the order of the older draft's.
    pub witnesses: Vec<Option<Witness>>,
    /// The setups, each starting fields of the newer model, in the order of the older draft's.
    pub setups: Vec<Option<Setup>>,
}

/// Lowers `draft` as [`lower`] does, and with it every rule, rule about runs, witness and
/// setup of `earlier`, an older version of the same model, so that each old part can be
/// compared with its namesake in the new model by what it means rather than how it is written.
///
/// Each part of `earlier` is read against the fields of `draft`, but with the constants and
/// the helper functions of `earlier`, as [`lower_with_earlier`] reads the rules. They share
/// the model's symbols, so they are only meaningful together with the model returned here.
///
/// # Errors
///
/// The problems of `draft`, exactly as [`lower`] gives them. A problem in `earlier` is never
/// an error.
pub fn lower_with_earlier_parts(
    draft: &Draft,
    earlier: &Draft,
) -> Result<(Model, EarlierParts), Vec<Problem>> {
    let (met, _) = lowered_with_earlier(draft, earlier, Symbols::default())?;
    lowered_with_earlier(draft, earlier, met.symbols.alphabetical())
}

fn lowered_with_earlier(
    draft: &Draft,
    earlier: &Draft,
    symbols: Symbols,
) -> Result<(Model, EarlierParts), Vec<Problem>> {
    let mut lowerer = Lowerer::reading(draft, symbols);
    let parts = lowerer.parts();
    if !lowerer.problems.is_empty() {
        return Err(lowerer.problems);
    }
    lowerer.draft = earlier;
    let runs = &earlier.runs;
    let at_base = EarlierParts {
        rules: earlier
            .rules
            .iter()
            .map(|rule| lowerer.rule(rule).ok())
            .collect(),
        eventually: runs
            .eventually
            .iter()
            .map(|rule| lowerer.eventually(rule).ok())
            .collect(),
        witnesses: runs
            .witnesses
            .iter()
            .map(|witness| lowerer.witness(witness).ok())
            .collect(),
        setups: runs
            .setups
            .iter()
            .map(|setup| lowerer.setup(setup, &parts.fields).ok())
            .collect(),
    };
    lowerer.problems.clear();
    lowerer.draft = draft;
    Ok((lowerer.finish(parts)?, at_base))
}

struct Parts {
    fields: Vec<Field>,
    actions: Vec<Action>,
    rules: Vec<Rule>,
    ends: Vec<End>,
    view: View,
    runs: Runs,
}

#[derive(Clone, Copy)]
enum Fixed {
    Start,
    Input,
}

impl Fixed {
    fn noun(self) -> &'static str {
        match self {
            Self::Start => "starting value",
            Self::Input => "input value",
        }
    }

    fn holder(self) -> &'static str {
        match self {
            Self::Start => "field",
            Self::Input => "input",
        }
    }
}

impl<'a> Lowerer<'a> {
    fn reading(draft: &'a Draft, symbols: Symbols) -> Self {
        Self {
            draft,
            symbols,
            problems: Vec::new(),
            fields: Vec::new(),
            in_flight: Vec::new(),
            depth: 0,
        }
    }

    fn parts(&mut self) -> Parts {
        let draft = self.draft;
        let mut fields = Vec::with_capacity(draft.fields.len());
        let mut types = Vec::with_capacity(draft.fields.len());
        for field in &draft.fields {
            if let Ok((lowered, value_type)) = self.field(field) {
                types.push((lowered.name.clone(), value_type));
                fields.push(lowered);
            }
        }
        self.fields = types;
        let actions: Vec<Action> = draft
            .actions
            .iter()
            .filter_map(|action| self.action(action).ok())
            .collect();
        let rules: Vec<Rule> = draft
            .rules
            .iter()
            .filter_map(|rule| self.rule(rule).ok())
            .collect();
        let ends: Vec<End> = draft
            .ends
            .iter()
            .filter_map(|end| self.end(end).ok())
            .collect();
        let view = View {
            title: draft.view.title.clone(),
            state: self.label(draft.view.state.as_ref()),
            group: self.label(draft.view.group.as_ref()),
            steps: draft.view.steps.clone(),
            colors: draft.view.colors.clone(),
        };
        let setups: Vec<Setup> = draft
            .runs
            .setups
            .iter()
            .filter_map(|setup| self.setup(setup, &fields).ok())
            .collect();
        let runs = Runs {
            setups,
            fair: draft
                .actions
                .iter()
                .enumerate()
                .filter(|(_, action)| action.fair)
                .map(|(position, _)| position)
                .collect(),
            eventually: draft
                .runs
                .eventually
                .iter()
                .filter_map(|rule| self.eventually(rule).ok())
                .collect(),
            witnesses: draft
                .runs
                .witnesses
                .iter()
                .filter_map(|witness| {
                    let known = self.problems.len();
                    let lowered = self.witness(witness).ok();
                    self.keep_once(known);
                    lowered
                })
                .collect(),
            ..Runs::default()
        };
        for (_, constant) in &draft.constants {
            let known = self.problems.len();
            self.term(constant, &mut Scope::default()).ok();
            self.keep_once(known);
        }
        Parts {
            fields,
            actions,
            rules,
            ends,
            view,
            runs,
        }
    }

    fn keep_once(&mut self, known: usize) {
        for problem in self.problems.split_off(known) {
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
    }

    fn finish(self, parts: Parts) -> Result<Model, Vec<Problem>> {
        if !self.problems.is_empty() {
            return Err(self.problems);
        }
        Ok(Model {
            name: self.draft.name.clone(),
            file: self.draft.file.clone(),
            line: self.draft.place.line,
            symbols: self.symbols,
            fields: parts.fields,
            actions: parts.actions,
            rules: parts.rules,
            ends: parts.ends,
            view: parts.view,
            runs: parts.runs,
        })
    }
}

impl Lowerer<'_> {
    fn stop(&mut self, place: Place, feature: &str, message: &str) -> Stop {
        self.problems
            .push(Problem::new(&self.draft.file, place, feature, message));
        Stop
    }

    fn field(&mut self, draft: &FieldDraft) -> Lowering<(Field, Type)> {
        let shaped = self.shape(&draft.shape)?;
        let starts = match (&draft.shape.initial, shaped.start) {
            (
                Some(Term {
                    kind: TermKind::Choices(listed),
                    ..
                }),
                _,
            ) => self.listed_starts(listed, &shaped.value_type, &shaped.domain)?,
            (Some(term), _) => {
                vec![self.constant(term, &shaped.value_type, &shaped.domain, Fixed::Start)?]
            }
            (None, Some(value)) => vec![value],
            (None, None) => self.all_values(&shaped.domain, draft.shape.place)?,
        };
        let field = Field {
            name: draft.name.clone(),
            symbol: self.symbols.intern(&draft.name),
            domain: shaped.domain,
            starts,
            guess: None,
        };
        Ok((field, shaped.value_type))
    }

    fn listed_starts(
        &mut self,
        listed: &[Term],
        value_type: &Type,
        domain: &Domain,
    ) -> Lowering<Vec<Value>> {
        let mut starts: Vec<Value> = Vec::with_capacity(listed.len());
        for term in listed {
            let value = self.constant(term, value_type, domain, Fixed::Start)?;
            if starts.contains(&value) {
                let shown = self.symbols.show(&value);
                return Err(self.stop(
                    term.place,
                    &format!("the starting value {shown} listed twice"),
                    "list each starting value once",
                ));
            }
            starts.push(value);
        }
        Ok(starts)
    }

    fn constant(
        &mut self,
        term: &Term,
        value_type: &Type,
        domain: &Domain,
        fixed: Fixed,
    ) -> Lowering<Value> {
        let mut scope = Scope::default();
        let lowered = self.term(term, &mut scope)?;
        let expression = self.coerce(lowered, value_type, term.place)?;
        let noun = fixed.noun();
        let value = match eval(&expression, &mut Frame::new(&[], scope.slots)) {
            Ok(value) => value,
            Err(fault) => {
                let article = if matches!(fixed, Fixed::Input) {
                    "an"
                } else {
                    "a"
                };
                return Err(self.stop(term.place, &format!("{article} {noun}"), &fault.describe()));
            }
        };
        if domain.contains(&value) {
            return Ok(value);
        }
        let shown = self.symbols.show(&value);
        Err(self.stop(
            term.place,
            &format!("the {noun} {shown}"),
            &format!("it is outside the values the {} declares", fixed.holder()),
        ))
    }

    fn all_values(&mut self, domain: &Domain, place: Place) -> Lowering<Vec<Value>> {
        if domain.count() > MOST_VALUES_LISTED {
            return Err(self.stop(
                place,
                "a declaration with more than a million values",
                "give it a starting value or narrower bounds, so every value can be tried",
            ));
        }
        Ok(domain.values())
    }

    fn action(&mut self, draft: &ActionDraft) -> Lowering<Action> {
        let mut scope = Scope::default();
        let mut inputs = Vec::with_capacity(draft.inputs.len());
        for (name, shape) in &draft.inputs {
            let shaped = self.shape(shape)?;
            let values = self.all_values(&shaped.domain, shape.place)?;
            let slot = scope.slot();
            scope.inputs.push((name.clone(), slot, shaped.value_type));
            inputs.push(Input {
                name: name.clone(),
                slot,
                domain: shaped.domain,
                values,
            });
        }
        let guard = match &draft.guard {
            Some(body) => {
                self.enter(body, &mut scope)?;
                self.truth(&body.term, &mut scope)?
            }
            None => Expression::Const(Value::Bool(true)),
        };
        self.enter(&draft.change, &mut scope)?;
        let updates = self.changes(&draft.change.term, &mut scope)?;
        let changed: Vec<bool> = updates.iter().map(Option::is_some).collect();
        let mut prepared =
            Code::together(std::iter::once(guard).chain(updates.into_iter().flatten())).into_iter();
        let guard = prepared
            .next()
            .expect("the guard is prepared first, before the updates");
        Ok(Action {
            id: draft.id.clone(),
            label: draft.label.clone(),
            line: draft.place.line,
            inputs,
            guard,
            updates: changed
                .into_iter()
                .map(|present| if present { prepared.next() } else { None })
                .collect(),
            slots: scope.slots,
        })
    }

    fn enter(&mut self, body: &ActionBody, scope: &mut Scope) -> Lowering<()> {
        scope.names.clear();
        bind_state(scope, body.state_name.as_ref());
        if let Some(input) = &body.input_name {
            scope.names.push((input.clone(), Binding::Inputs));
        }
        for name in &body.taken {
            let Some((slot, value_type)) = scope.input(name) else {
                return Err(self.stop(
                    body.term.place,
                    &format!("the input `{name}`"),
                    "the action declares no input with this name",
                ));
            };
            scope
                .names
                .push((name.clone(), Binding::Local(slot, value_type)));
        }
        Ok(())
    }

    fn changes(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Vec<Option<Expression>>> {
        if self.depth >= MOST_NESTING {
            return Err(self.stop(term.place, "a deeply nested expression", TOO_DEEP));
        }
        self.depth = self.depth.saturating_add(1);
        let lowered = self.changes_of(term, scope);
        self.depth = self.depth.saturating_sub(1);
        lowered
    }

    fn changes_of(&mut self, term: &Term, scope: &mut Scope) -> Lowering<Vec<Option<Expression>>> {
        if let TermKind::Record { base, fields, .. } = &term.kind {
            return self.changed_fields(base.as_deref(), fields, scope);
        }
        if let TermKind::Wrap(inner) | TermKind::Updates(inner) = &term.kind {
            return self.changes(inner, scope);
        }
        if let TermKind::Name(owner) = &term.kind
            && matches!(scope.find(owner), Some(Binding::State))
        {
            return Ok(vec![None; self.fields.len()]);
        }
        if let TermKind::Unpack {
            value,
            name,
            present,
            absent,
            absent_first: false,
        } = &term.kind
        {
            return self.unpack_changes((value, name, present, absent), scope);
        }
        if let TermKind::Helper {
            kind,
            name,
            arguments,
        } = &term.kind
        {
            return self.helper_changes(*kind, name, arguments, term.place, scope);
        }
        if let TermKind::Bind { name, value, body } = &term.kind {
            let bound = self.bound(name, value, scope)?;
            let slot = scope.slot();
            scope
                .names
                .push((name.clone(), Binding::Local(slot, bound.value_type)));
            let inner = self.changes(body, scope);
            scope.names.pop();
            return Ok(inner?
                .into_iter()
                .map(|update| {
                    update.map(|expression| Expression::Bind {
                        slot,
                        value: Box::new(bound.expression.clone()),
                        body: Box::new(expression),
                    })
                })
                .collect());
        }
        if let TermKind::Choose(test, yes, no) = &term.kind {
            let tested = self.truth(test, scope)?;
            let first = self.changes(yes, scope)?;
            let second = self.changes(no, scope)?;
            return Ok(first
                .into_iter()
                .zip(second)
                .enumerate()
                .map(|(index, pair)| match pair {
                    (None, None) => None,
                    (yes_expression, no_expression) => Some(Expression::Choose(
                        Box::new(tested.clone()),
                        Box::new(yes_expression.unwrap_or(Expression::Field(index))),
                        Box::new(no_expression.unwrap_or(Expression::Field(index))),
                    )),
                })
                .collect());
        }
        Err(self.stop(
            term.place,
            "an action result that is not a record of fields",
            "an action gives back only the fields it changes, as a record",
        ))
    }

    fn changed_fields(
        &mut self,
        base: Option<&Term>,
        fields: &[(String, Term)],
        scope: &mut Scope,
    ) -> Lowering<Vec<Option<Expression>>> {
        let mut updates = vec![None; self.fields.len()];
        if let Some(spread) = base {
            match &spread.kind {
                TermKind::Name(owner) if matches!(scope.find(owner), Some(Binding::State)) => {}
                TermKind::Helper {
                    kind,
                    name,
                    arguments,
                } => {
                    updates = self.helper_changes(*kind, name, arguments, spread.place, scope)?;
                }
                _ => {
                    return Err(self.stop(
                        spread.place,
                        "a spread in an action result",
                        "an action gives back only the fields it changes; spread the state, \
                         `..self.clone()`, or a helper that returns `Self`, `..self.helper(..)`",
                    ));
                }
            }
        }
        for (name, value) in fields {
            let found = self
                .fields
                .iter()
                .enumerate()
                .find(|(_, (known, _))| known == name)
                .map(|(index, (_, value_type))| (index, value_type.clone()));
            let Some((index, wanted)) = found else {
                return Err(self.stop(
                    value.place,
                    &format!("the state field `{name}`"),
                    "the model declares no field with this name",
                ));
            };
            let lowered = self.term(value, scope)?;
            let coerced = self.coerce(lowered, &wanted, value.place)?;
            if let Some(update) = updates.get_mut(index) {
                *update = Some(match update.take() {
                    Some(dropped) => Expression::Bind {
                        slot: scope.slot(),
                        value: Box::new(dropped),
                        body: Box::new(coerced),
                    },
                    None => coerced,
                });
            }
        }
        Ok(updates)
    }

    fn rule(&mut self, draft: &RuleDraft) -> Lowering<Rule> {
        let mut scope = Scope::default();
        bind_state(&mut scope, draft.state_name.as_ref());
        let holds = self.truth(&draft.holds, &mut scope)?;
        Ok(Rule {
            id: draft.id.clone(),
            says: draft.says.clone(),
            line: draft.place.line,
            text: draft.text.clone(),
            holds: Code::new(holds),
            slots: scope.slots,
        })
    }

    fn end(&mut self, draft: &EndDraft) -> Lowering<End> {
        let mut scope = Scope::default();
        bind_state(&mut scope, draft.state_name.as_ref());
        let when = self.truth(&draft.when, &mut scope)?;
        Ok(End {
            id: draft.id.clone(),
            says: draft.says.clone(),
            when: Code::new(when),
            slots: scope.slots,
        })
    }

    fn condition(&mut self, draft: &ConditionDraft, scope: &mut Scope) -> Lowering<Expression> {
        scope.names.clear();
        bind_state(scope, draft.state_name.as_ref());
        self.truth(&draft.term, scope)
    }

    fn eventually(&mut self, draft: &EventuallyDraft) -> Lowering<Eventually> {
        let mut scope = Scope::default();
        let after = match &draft.after {
            Some(condition) => Some(Code::new(self.condition(condition, &mut scope)?)),
            None => None,
        };
        let reaches = Code::new(self.condition(&draft.reaches, &mut scope)?);
        Ok(Eventually {
            id: draft.id.clone(),
            says: draft.says.clone(),
            line: draft.place.line,
            after,
            reaches,
            slots: scope.slots,
            fair: None,
        })
    }

    fn setup(&mut self, draft: &SetupDraft, fields: &[Field]) -> Lowering<Setup> {
        let mut starts: Vec<(usize, Value)> = Vec::with_capacity(draft.starts.len());
        for (name, place, term) in &draft.starts {
            let found = self
                .fields
                .iter()
                .position(|(known, _)| known == name)
                .and_then(|position| {
                    let (_, value_type) = self.fields.get(position)?;
                    Some((
                        position,
                        value_type.clone(),
                        fields.get(position)?.domain.clone(),
                    ))
                });
            let Some((position, value_type, domain)) = found else {
                return Err(self.stop(
                    *place,
                    &format!("the field `{name}`"),
                    "the model has no field with this name",
                ));
            };
            if starts.iter().any(|(earlier, _)| *earlier == position) {
                return Err(self.stop(
                    *place,
                    &format!("the field `{name}`"),
                    "the setup starts this field twice",
                ));
            }
            starts.push((
                position,
                self.constant(term, &value_type, &domain, Fixed::Start)?,
            ));
        }
        Ok(Setup {
            id: draft.id.clone(),
            says: draft.says.clone(),
            line: draft.place.line,
            starts,
        })
    }

    fn witness(&mut self, draft: &WitnessDraft) -> Lowering<Witness> {
        let setup = match &draft.setup {
            Some((id, place)) => {
                let found = self
                    .draft
                    .runs
                    .setups
                    .iter()
                    .position(|setup| setup.id == *id);
                let Some(position) = found else {
                    return Err(self.stop(
                        *place,
                        &format!("the setup `{id}`"),
                        "the model has no setup with this id",
                    ));
                };
                Some(position)
            }
            None => None,
        };
        let mut steps = Vec::with_capacity(draft.steps.len());
        for step in &draft.steps {
            steps.push(self.played(step)?);
        }
        let mut scope = Scope::default();
        bind_state(&mut scope, draft.state_name.as_ref());
        let expect = self.truth(&draft.expect, &mut scope)?;
        Ok(Witness {
            id: draft.id.clone(),
            says: draft.says.clone(),
            line: draft.place.line,
            setup,
            steps,
            expect: Code::new(expect),
            slots: scope.slots,
        })
    }

    fn played(&mut self, step: &StepDraft) -> Lowering<Played> {
        let draft = self.draft;
        let id = &step.action;
        let found = draft
            .actions
            .iter()
            .enumerate()
            .find(|(_, action)| action.id == *id);
        let Some((position, action)) = found else {
            return Err(self.stop(
                step.place,
                &format!("the step `{id}`"),
                "the model has no action with this id",
            ));
        };
        for (position, (name, value)) in step.inputs.iter().enumerate() {
            if !action.inputs.iter().any(|(known, _)| known == name) {
                return Err(self.stop(
                    value.place,
                    &format!("the input `{name}`"),
                    &format!("the action `{id}` declares no input with this name"),
                ));
            }
            if step
                .inputs
                .iter()
                .take(position)
                .any(|(earlier, _)| earlier == name)
            {
                return Err(self.stop(
                    value.place,
                    &format!("the input `{name}`"),
                    "the step gives this input a value twice",
                ));
            }
        }
        let mut input = Vec::with_capacity(action.inputs.len());
        for (name, shape) in &action.inputs {
            let Some((_, term)) = step.inputs.iter().find(|(given, _)| given == name) else {
                return Err(self.stop(
                    step.place,
                    &format!("the step `{id}`"),
                    &format!("the action takes the input `{name}`, and the step gives it no value"),
                ));
            };
            let shaped = self.shape(shape)?;
            input.push(self.constant(term, &shaped.value_type, &shaped.domain, Fixed::Input)?);
        }
        Ok(Played {
            action: position,
            input,
        })
    }

    fn label(&mut self, draft: Option<&LabelDraft>) -> Option<Label> {
        let found = draft?;
        let mut scope = Scope::default();
        bind_state(&mut scope, found.state_name.as_ref());
        let pieces = if let TermKind::Template(parts) = &found.term.kind {
            let mut pieces = Vec::with_capacity(parts.len());
            for part in parts {
                pieces.push(self.piece(part, found.term.place, &mut scope).ok()?);
            }
            pieces
        } else {
            vec![self.shown(&found.term, Shown::Display, &mut scope).ok()?]
        };
        Some(Label {
            pieces,
            slots: scope.slots,
        })
    }

    fn shown(&mut self, term: &Term, how: Shown, scope: &mut Scope) -> Lowering<Piece> {
        let typed = self.term(term, scope)?;
        if self.is_rust() {
            let (feature, why) = match (&typed.value_type, how) {
                (Type::Bool | Type::Int(_), Shown::Display | Shown::Debug)
                | (Type::Text, Shown::Display | Shown::Owned)
                | (Type::Variant(_), Shown::Debug) => {
                    return Ok(Piece::Shown(Code::new(typed.expression)));
                }
                (Type::Bool | Type::Int(_), Shown::Owned) => (
                    "`.to_owned()`",
                    "`.to_owned()` of a boolean or a number is that boolean or number, not a \
                     `String`, and Rust refuses it: write `.to_string()`",
                ),
                (Type::Text, Shown::Debug) => (
                    "`{:?}`",
                    "`{:?}` prints a text in quotes and the chart prints it without: write `{}`",
                ),
                (Type::Variant(_), Shown::Display) => (
                    "`{}`",
                    "an enum has no `Display`, so `{}` and `.to_string()` of an enum variant do \
                     not compile: write `{:?}`",
                ),
                (Type::Variant(_), Shown::Owned) => (
                    "`.to_owned()`",
                    "`.to_owned()` of an enum variant is the variant, not a `String`, and Rust \
                     refuses it: write `format!(\"{:?}\", value)`",
                ),
                _ => (
                    "a value in a label",
                    "a Rust label shows a boolean, a number, an enum variant or a text: `Debug` \
                     prints anything else differently from the chart",
                ),
            };
            return Err(self.stop(term.place, feature, why));
        }
        Ok(Piece::Shown(Code::new(typed.expression)))
    }

    fn piece(&mut self, part: &TemplatePiece, place: Place, scope: &mut Scope) -> Lowering<Piece> {
        match part {
            TemplatePiece::Text(text) => Ok(Piece::Text(text.clone())),
            TemplatePiece::Value(term) => self.shown(term, Shown::Display, scope),
            TemplatePiece::Debug(term) => self.shown(term, Shown::Debug, scope),
            TemplatePiece::Owned(term) => self.shown(term, Shown::Owned, scope),
            _ => Err(self.stop(
                place,
                "a part of a template string",
                "this version of the checker does not know it",
            )),
        }
    }

    fn int_shaped(
        &mut self,
        place: Place,
        (low, high): (i64, i64),
        value_type: Option<IntType>,
    ) -> Lowering<Shaped> {
        if low > high {
            return Err(self.stop(
                place,
                &format!("a number range from {low} to {high}"),
                "the lower bound is above the upper bound",
            ));
        }
        Ok(plain(Domain::Int { low, high }, Type::Int(value_type)))
    }

    fn shape(&mut self, shape: &Shape) -> Lowering<Shaped> {
        match &shape.kind {
            ShapeKind::Bool => Ok(plain(Domain::Bool, Type::Bool)),
            ShapeKind::Text => Ok(plain(Domain::OneOf(Vec::new()), Type::Text)),
            ShapeKind::Int {
                low,
                high,
                value_type,
            } => self.int_shaped(shape.place, (*low, *high), *value_type),
            ShapeKind::OneOf(options) => self.one_of(options, shape.place),
            ShapeKind::Optional(inner) => {
                let shaped = self.shape(inner)?;
                if matches!(shaped.domain, Domain::Optional(_)) {
                    return Err(self.stop(
                        shape.place,
                        "an optional value inside an optional value",
                        "an optional value can't hold another optional value or an owned lock",
                    ));
                }
                Ok(plain(
                    Domain::Optional(Box::new(shaped.domain)),
                    Type::optional(shaped.value_type),
                ))
            }
            ShapeKind::Record { owner, fields } => self.record_shape(owner.as_deref(), fields),
            ShapeKind::Set(item) => {
                let shaped = self.shape(item)?;
                Ok(Shaped {
                    domain: Domain::Set(Box::new(shaped.domain)),
                    value_type: Type::Set(Box::new(shaped.value_type)),
                    start: Some(Value::set(BTreeSet::new())),
                })
            }
            ShapeKind::Map(key, value) => {
                let keys = self.shape(key)?;
                let values = self.held(value, "a map value")?;
                Ok(Shaped {
                    domain: Domain::Map(Box::new(keys.domain), Box::new(values.domain)),
                    value_type: Type::Map(Box::new(keys.value_type), Box::new(values.value_type)),
                    start: Some(Value::map(BTreeMap::new())),
                })
            }
            ShapeKind::Sequence { item, max } => {
                let shaped = self.held(item, "a sequence item")?;
                Ok(Shaped {
                    domain: Domain::Sequence {
                        item: Box::new(shaped.domain),
                        max: *max,
                    },
                    value_type: Type::Sequence(Box::new(shaped.value_type)),
                    start: Some(Value::sequence(Vec::new())),
                })
            }
            ShapeKind::Queue { item, capacity } => {
                let shaped = self.held(item, "a queue item")?;
                Ok(Shaped {
                    domain: Domain::Sequence {
                        item: Box::new(shaped.domain),
                        max: *capacity,
                    },
                    value_type: Type::Queue(Box::new(shaped.value_type), *capacity),
                    start: Some(Value::sequence(Vec::new())),
                })
            }
            ShapeKind::Lock(owner) => self.lock_shape(owner.as_deref(), shape.place),
            ShapeKind::Timer => Ok(self.staged(&["idle", "running", "fired"], Type::Timer)),
            ShapeKind::Request => {
                Ok(self.staged(&["idle", "pending", "succeeded", "failed"], Type::Request))
            }
            ShapeKind::Retry { max } => {
                if *max < 0 {
                    return Err(self.stop(
                        shape.place,
                        &format!("a retry counter with a max of {max}"),
                        "the most attempts can't be below zero",
                    ));
                }
                Ok(Shaped {
                    domain: Domain::Int { low: 0, high: *max },
                    value_type: Type::Retry(*max),
                    start: Some(Value::Int(0)),
                })
            }
            _ => Err(self.stop(
                shape.place,
                "a declaration",
                "this version of the checker does not know it",
            )),
        }
    }

    fn held(&mut self, shape: &Shape, what: &str) -> Lowering<Shaped> {
        let shaped = self.shape(shape)?;
        if matches!(shaped.value_type, Type::Lock(Some(_))) {
            return Err(self.stop(
                shape.place,
                &format!("a lock with an owner as {what}"),
                "reading it gives an optional value, and a free lock is already the value \
                 `null`, so a free lock could not be told from no lock: keep the owner in an \
                 optional field of a record",
            ));
        }
        if self.is_rust() && matches!(shaped.value_type, Type::Optional(_)) {
            return Err(self.stop(
                shape.place,
                &format!("an optional value as {what}"),
                "in Rust reading it gives `Some(None)`, an optional value inside an optional \
                 value, which the checker can't tell from `None`: hold a record with an \
                 optional field, or leave the entry out",
            ));
        }
        Ok(shaped)
    }

    fn staged(&mut self, stages: &[&str], value_type: Type) -> Shaped {
        let values: Vec<Value> = stages
            .iter()
            .map(|stage| Value::Str(self.symbols.intern(stage)))
            .collect();
        Shaped {
            start: values.first().cloned(),
            domain: Domain::OneOf(values),
            value_type,
        }
    }

    fn lock_shape(&mut self, owner: Option<&Shape>, place: Place) -> Lowering<Shaped> {
        let Some(owned_by) = owner else {
            return Ok(Shaped {
                domain: Domain::Bool,
                value_type: Type::Lock(None),
                start: Some(Value::Bool(false)),
            });
        };
        let shaped = self.shape(owned_by)?;
        if matches!(shaped.domain, Domain::Optional(_)) {
            return Err(self.stop(
                place,
                "a lock owned by an optional value",
                "a free lock already has no owner, so the owner can't be optional",
            ));
        }
        Ok(Shaped {
            domain: Domain::Optional(Box::new(shaped.domain)),
            value_type: Type::Lock(Some(Box::new(shaped.value_type))),
            start: Some(Value::Null),
        })
    }

    fn record_shape(
        &mut self,
        owner: Option<&str>,
        fields: &[(String, Shape)],
    ) -> Lowering<Shaped> {
        let mut domains = Vec::with_capacity(fields.len());
        let mut types = Vec::with_capacity(fields.len());
        for (name, inner) in fields {
            let shaped = self.shape(inner)?;
            domains.push((self.symbols.intern(name), shaped.domain));
            types.push((name.clone(), shaped.value_type));
        }
        Ok(plain(
            Domain::Record(domains),
            Type::named(owner.map(str::to_owned), types),
        ))
    }

    fn one_of(&mut self, options: &[Term], place: Place) -> Lowering<Shaped> {
        let mut values = Vec::with_capacity(options.len());
        let mut value_type = Type::Unknown;
        for option in options {
            let (value, found) = match &option.kind {
                TermKind::Text(text) => (Value::Str(self.symbols.intern(text)), Type::Text),
                TermKind::Variant { owner, name } => (
                    Value::Str(self.symbols.intern(name)),
                    Type::Variant(owner.clone()),
                ),
                TermKind::Int(number) => (Value::Int(*number), Type::Int(None)),
                TermKind::Declared { shape, value } => match (&shape.kind, &value.kind) {
                    (ShapeKind::Int { value_type, .. }, TermKind::Int(number)) => {
                        (Value::Int(*number), Type::Int(*value_type))
                    }
                    _ => {
                        return Err(self.stop(
                            option.place,
                            "a choice that is not a plain value",
                            "list text, numbers or booleans",
                        ));
                    }
                },
                TermKind::Bool(flag) => (Value::Bool(*flag), Type::Bool),
                _ => {
                    return Err(self.stop(
                        option.place,
                        "a choice that is not a plain value",
                        "list text, numbers or booleans",
                    ));
                }
            };
            if !value_type.fits(&found) {
                return Err(self.stop(
                    option.place,
                    "choices of different kinds",
                    "every choice in one list must be the same kind of value",
                ));
            }
            value_type = found;
            if values.contains(&value) {
                let shown = self.symbols.show(&value);
                return Err(self.stop(
                    option.place,
                    &format!("the choice {shown} listed twice"),
                    "list each value once",
                ));
            }
            values.push(value);
        }
        if values.is_empty() {
            return Err(self.stop(place, "an empty list of choices", "list at least one value"));
        }
        Ok(plain(Domain::OneOf(values), value_type))
    }
}

#[derive(Clone, Copy)]
enum Shown {
    Display,
    Debug,
    Owned,
}

fn plain(domain: Domain, value_type: Type) -> Shaped {
    Shaped {
        domain,
        value_type,
        start: None,
    }
}

fn bind_state(scope: &mut Scope, state_name: Option<&String>) {
    if let Some(name) = state_name {
        scope.names.push((name.clone(), Binding::State));
    }
}

impl From<Typed> for Expression {
    fn from(typed: Typed) -> Self {
        typed.expression
    }
}
