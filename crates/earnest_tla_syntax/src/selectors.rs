use crate::{
    Bound, Declared, Defined, Definition, Expression, ExpressionKind as Kind, Module, Name,
    Segment, Selector, Statement, Unit,
};
use std::collections::HashMap;

pub(super) fn expand(module: &mut Module) {
    let mut cache = HashMap::new();
    let mut preceding = HashMap::new();
    let mut additions = HashMap::new();
    for index in 0..module.units.len() {
        let (before, after) = module.units.split_at_mut(index);
        let mut context = Context {
            before,
            cache: &mut cache,
            preceding: &preceding,
            additions: &mut additions,
        };
        let unit = &mut after[0];
        context.unit(unit);
        if let Unit::Definition(definition) = unit {
            preceding.insert(definition.name.text.clone(), index);
        }
    }
    if !additions.is_empty() {
        for (index, unit) in std::mem::take(&mut module.units).into_iter().enumerate() {
            module.units.push(unit);
            if let Some(extra) = additions.remove(&index) {
                module.units.extend(extra);
            }
        }
    }
}

type SelectorPath = Vec<(String, usize)>;

fn named(segment: &Segment) -> bool {
    let text = segment.name.text.as_str();
    !matches!(text, "" | "@" | ":" | "<<" | ">>")
        && !text.starts_with(|character: char| character.is_ascii_digit())
}

fn valid_colons(path: &[Segment]) -> bool {
    path.iter().enumerate().all(|(index, segment)| {
        segment.name.text != ":"
            || (index > 0 && named(&path[index - 1]) && path.get(index + 1).is_none_or(named))
    })
}

struct Context<'scope> {
    before: &'scope [Unit],
    cache: &'scope mut HashMap<SelectorPath, String>,
    preceding: &'scope HashMap<String, usize>,
    additions: &'scope mut HashMap<usize, Vec<Unit>>,
}

impl Context<'_> {
    fn unit(&mut self, unit: &mut Unit) {
        match unit {
            Unit::Definition(definition) => match &mut definition.body {
                Defined::Operator { body, .. } => self.visit(body),
                Defined::Function { bounds, body } => {
                    self.ranges(bounds);
                    self.visit(body);
                }
                Defined::Instance { instance, .. } => self.fields(&mut instance.substitutions),
            },
            Unit::Instance(instance) => self.fields(&mut instance.substitutions),
            Unit::Assume(assumption) => self.visit(&mut assumption.body),
            Unit::Theorem(theorem) => {
                if let Statement::Formula(expression) = &mut theorem.body {
                    self.visit(expression);
                }
            }
            Unit::Module(inner) => expand(inner),
            _ => {}
        }
    }

    fn ranges(&mut self, bounds: &mut [Bound]) {
        for bound in bounds {
            if let Some(set) = &mut bound.set {
                self.visit(set);
            }
        }
    }

    fn fields(&mut self, fields: &mut [(Name, Expression)]) {
        for (_, expression) in fields {
            self.visit(expression);
        }
    }

    fn items(&mut self, items: &mut [Expression]) {
        for item in items {
            self.visit(item);
        }
    }

    fn visit(&mut self, expression: &mut Expression) {
        match &mut expression.kind {
            Kind::Name(path) => {
                for segment in path.iter_mut() {
                    self.items(&mut segment.arguments);
                }
                if path.len() > 1
                    && let Some(replacement) = self.selection(path)
                {
                    *path = vec![replacement];
                }
            }
            Kind::Parens(body)
            | Kind::Prefix(_, body)
            | Kind::Postfix(_, body)
            | Kind::Field(body, _)
            | Kind::Lambda(_, body)
            | Kind::Label(_, _, body) => self.visit(body),
            Kind::Infix(_, left, right)
            | Kind::Functions(left, right)
            | Kind::Square(left, right)
            | Kind::Angle(left, right)
            | Kind::Fair(_, left, right) => {
                self.visit(left);
                self.visit(right);
            }
            Kind::Product(items)
            | Kind::Bullets(_, items)
            | Kind::SetOf(items)
            | Kind::Tuple(items) => self.items(items),
            Kind::If(condition, yes, no) => {
                self.visit(condition);
                self.visit(yes);
                self.visit(no);
            }
            Kind::Case(arms, other) => {
                for (condition, body) in arms {
                    self.visit(condition);
                    self.visit(body);
                }
                if let Some(body) = other {
                    self.visit(body);
                }
            }
            Kind::Let(units, body) => {
                for unit in units {
                    self.unit(unit);
                }
                self.visit(body);
            }
            Kind::Quantified(_, bounds, body)
            | Kind::Image(body, bounds)
            | Kind::Function(bounds, body) => {
                self.ranges(bounds);
                self.visit(body);
            }
            Kind::Choose(bound, body) | Kind::Filter(bound, body) => {
                self.ranges(std::slice::from_mut(bound));
                self.visit(body);
            }
            Kind::Record(fields) | Kind::Records(fields) => self.fields(fields),
            Kind::Except(base, changes) => {
                self.visit(base);
                for change in changes {
                    for selector in &mut change.path {
                        if let Selector::Index(items) = selector {
                            self.items(items);
                        }
                    }
                    self.visit(&mut change.value);
                }
            }
            Kind::Apply(base, args) => {
                self.visit(base);
                self.items(args);
            }
            Kind::Number(_)
            | Kind::Text(_)
            | Kind::Old
            | Kind::StepName { .. }
            | Kind::ModuleName(_) => {}
        }
    }

    fn selection(&mut self, path: &[Segment]) -> Option<Segment> {
        let (first, rest) = path.split_first()?;
        let index = *self.preceding.get(&first.name.text)?;
        let Unit::Definition(Definition {
            body: Defined::Operator { parameters, body },
            ..
        }) = &self.before[index]
        else {
            return None;
        };
        if path.len() > crate::MOST_NESTING
            || !valid_colons(path)
            || (!first.arguments.is_empty() && first.arguments.len() != parameters.len())
        {
            return None;
        }
        let key = path
            .iter()
            .map(|segment| (segment.name.text.clone(), segment.arguments.len()))
            .collect::<SelectorPath>();
        if let Some(text) = self.cache.get(&key) {
            return Some(Segment {
                name: Name {
                    text: text.clone(),
                    place: first.name.place,
                },
                arguments: path
                    .iter()
                    .flat_map(|segment| segment.arguments.iter().cloned())
                    .collect(),
            });
        }
        let mut selected = Selection {
            path: rest,
            parameters: parameters.clone(),
            arguments: first.arguments.clone(),
        };
        let body = selected.descend(body, rest)?;
        let extra = self.additions.entry(index).or_default();
        let name = Name {
            text: format!("$Subexpression_{index}_{}", extra.len()),
            place: first.name.place,
        };
        self.cache.insert(key, name.text.clone());
        extra.push(Unit::Definition(Definition {
            local: true,
            name: name.clone(),
            body: Defined::Operator {
                parameters: selected.parameters,
                body,
            },
        }));
        Some(Segment {
            name,
            arguments: selected.arguments,
        })
    }
}

struct Selection<'path> {
    path: &'path [Segment],
    parameters: Vec<Declared>,
    arguments: Vec<Expression>,
}

fn position(segment: &Segment, count: usize) -> Option<usize> {
    let number: usize = match segment.name.text.as_str() {
        "<<" => 1,
        ">>" if count == 2 => 2,
        text => text.parse().ok()?,
    };
    number.checked_sub(1).filter(|index| *index < count)
}

fn binder(source: &Expression) -> Option<(&[Bound], &Expression)> {
    match &source.kind {
        Kind::Quantified(_, bounds, body)
        | Kind::Function(bounds, body)
        | Kind::Image(body, bounds) => Some((bounds, body)),
        Kind::Filter(bound, body) | Kind::Choose(bound, body) => {
            Some((std::slice::from_ref(bound), body))
        }
        _ => None,
    }
}

impl Selection<'_> {
    fn bind<'name>(&mut self, names: impl Iterator<Item = &'name Name>, selector: &Segment) {
        self.parameters.extend(names.map(|name| Declared {
            name: name.clone(),
            arity: 0,
        }));
        self.arguments.extend(selector.arguments.iter().cloned());
    }

    fn descend(&mut self, source: &Expression, path: &[Segment]) -> Option<Expression> {
        let Some((selector, rest)) = path.split_first() else {
            return Some(source.clone());
        };
        if let Kind::Parens(body) = &source.kind {
            return self.descend(body, path);
        }
        let text = selector.name.text.as_str();
        if text == ":" && selector.arguments.is_empty() {
            return self.descend(source, rest);
        }
        if let Kind::Let(units, body) = &source.kind {
            let position = self.path.len() - path.len();
            if named(selector) && (position == 0 || named(&self.path[position - 1])) {
                return None;
            }
            return self.local(units, body, selector, rest);
        }
        if let Kind::Label(name, parameters, body) = &source.kind {
            if name.text == text && parameters.is_empty() && selector.arguments.is_empty() {
                return self.descend(body, rest);
            }
            return self.descend(body, path);
        }
        if let Some((bounds, body)) = binder(source) {
            if matches!(text, "" | "@") {
                let names = bounds.iter().flat_map(|bound| &bound.names);
                if (text.is_empty() && names.clone().count() != selector.arguments.len())
                    || (text == "@" && !selector.arguments.is_empty())
                {
                    return None;
                }
                self.bind(names, selector);
                return self.descend(body, rest);
            }
            if let Kind::Label(label, names, inner) = &body.kind
                && label.text == text
                && (selector.arguments.is_empty() || selector.arguments.len() == names.len())
                && names.iter().map(|name| &name.text).eq(bounds
                    .iter()
                    .flat_map(|bound| &bound.names)
                    .map(|name| &name.text))
            {
                self.bind(names.iter(), selector);
                return self.descend(inner, rest);
            }
            if !selector.arguments.is_empty() {
                return None;
            }
            let range = bounds[position(selector, bounds.len())?].set.as_ref()?;
            return self.descend(range, rest);
        }
        if !selector.arguments.is_empty() {
            return None;
        }
        self.operand(source, selector, rest)
    }

    fn operand(
        &mut self,
        source: &Expression,
        selector: &Segment,
        rest: &[Segment],
    ) -> Option<Expression> {
        let at = |len| position(selector, len);
        let child = match &source.kind {
            Kind::Infix(_, left, right)
            | Kind::Functions(left, right)
            | Kind::Square(left, right)
            | Kind::Angle(left, right)
            | Kind::Fair(_, left, right) => [left.as_ref(), right.as_ref()][at(2)?],
            Kind::Prefix(_, inner) | Kind::Postfix(_, inner) => {
                at(1)?;
                inner
            }
            Kind::If(condition, yes, no) => [condition.as_ref(), yes.as_ref(), no.as_ref()][at(3)?],
            Kind::Name(segments) if segments.len() == 1 => {
                let args = &segments[0].arguments;
                &args[at(args.len())?]
            }
            Kind::Product(items)
            | Kind::Bullets(_, items)
            | Kind::SetOf(items)
            | Kind::Tuple(items) => &items[at(items.len())?],
            Kind::Apply(base, arguments) if arguments.len() == 1 => {
                [base.as_ref(), &arguments[0]][at(2)?]
            }
            Kind::Field(record, name) => {
                if at(2)? == 0 {
                    record
                } else {
                    return rest.is_empty().then(|| Expression {
                        kind: Kind::Text(name.text.clone()),
                        place: name.place,
                    });
                }
            }
            Kind::Record(fields) | Kind::Records(fields) => &fields[at(fields.len())?].1,
            Kind::Except(base, changes) if at(changes.len() + 1)? == 0 => base,
            Kind::Case(arms, other) => {
                let arm = at(arms.len() + usize::from(other.is_some()))?;
                let (side, tail) = rest.split_first()?;
                if !side.arguments.is_empty() {
                    return None;
                }
                let side = position(side, 2)?;
                let selected = if let Some((guard, value)) = arms.get(arm) {
                    [guard, value][side]
                } else if side == 1 {
                    other.as_deref()?
                } else {
                    return None;
                };
                return self.descend(selected, tail);
            }
            _ => return None,
        };
        self.descend(child, rest)
    }

    fn local(
        &mut self,
        units: &[Unit],
        body: &Expression,
        selector: &Segment,
        rest: &[Segment],
    ) -> Option<Expression> {
        let (scope, inner) = if position(selector, 1) == Some(0) && selector.arguments.is_empty() {
            (units, self.descend(body, rest)?)
        } else {
            let index=units.iter().position(|unit|matches!(unit,Unit::Definition(definition) if definition.name.text==selector.name.text))?;
            let Unit::Definition(Definition {
                body: Defined::Operator { parameters, body },
                ..
            }) = &units[index]
            else {
                return None;
            };
            if !selector.arguments.is_empty() && parameters.len() != selector.arguments.len() {
                return None;
            }
            self.parameters.extend(parameters.iter().cloned());
            self.arguments.extend(selector.arguments.iter().cloned());
            (&units[..index], self.descend(body, rest)?)
        };
        if scope.is_empty() {
            return Some(inner);
        }
        Some(Expression {
            place: body.place,
            kind: Kind::Let(scope.to_vec(), Box::new(inner)),
        })
    }
}
