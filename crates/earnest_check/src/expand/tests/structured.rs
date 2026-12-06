use super::super::{FromRows, Move};
use super::{Given, Path, Seed, judged, model_of};
use crate::store::{Lookup, Store};
use earnest_ir::{
    Action, Code, End, Expression, Field, Flat, Frame, Input, MapOperator, Math, Model, Operator,
    Order, Rule, SequenceOperator, SetOperator, Shelf, Sweep,
};
use earnest_value::{Domain, IntType, Symbol, Symbols, Value};

const SLOTS: usize = 32;
const COLOUR_INPUT: usize = 0;
const NUMBER_INPUT: usize = 1;
const FIRST_LOCAL: usize = 2;
const TOP: i64 = 3;
const WIDER: i64 = 20;
const WIDEST: i64 = 2000;
const WIDEST_X: i64 = 29;

#[derive(Clone, Copy, PartialEq, Eq)]
enum FieldType {
    Bool,
    Int,
    Colour,
    Maybe,
    Map,
    Set,
    Sequence,
    Record,
    Bag,
    Item,
}

const TYPES: [FieldType; 10] = [
    FieldType::Bool,
    FieldType::Int,
    FieldType::Colour,
    FieldType::Maybe,
    FieldType::Map,
    FieldType::Set,
    FieldType::Sequence,
    FieldType::Record,
    FieldType::Bag,
    FieldType::Item,
];

const FIELD_TYPES: [FieldType; 8] = [
    FieldType::Bool,
    FieldType::Int,
    FieldType::Colour,
    FieldType::Map,
    FieldType::Set,
    FieldType::Sequence,
    FieldType::Record,
    FieldType::Bag,
];

struct Names {
    colours: Vec<Value>,
    name_a: Symbol,
    name_b: Symbol,
    name_x: Symbol,
    name_y: Symbol,
}

struct Gen<'n> {
    seed: Seed,
    names: &'n Names,
    locals: Vec<(usize, FieldType)>,
    next: usize,
}

fn apply(operator: Operator, items: Vec<Expression>) -> Expression {
    Expression::Apply(operator, items)
}

fn int(number: i64) -> Expression {
    Expression::Const(Value::Int(number))
}

impl Gen<'_> {
    fn pick<T: Copy>(&mut self, all: &[T]) -> T {
        all[self.seed.below(all.len())]
    }

    fn colour(&mut self) -> Value {
        let all = self.names.colours.clone();
        all[self.seed.below(all.len())].clone()
    }

    fn leaf(&mut self, value_type: FieldType) -> Expression {
        let locals: Vec<usize> = self
            .locals
            .iter()
            .filter(|(_, local)| *local == value_type)
            .map(|(slot, _)| *slot)
            .collect();
        if !locals.is_empty() && self.seed.below(2) == 0 {
            return Expression::Local(locals[self.seed.below(locals.len())]);
        }
        match value_type {
            FieldType::Bool => match self.seed.below(3) {
                0 => Expression::Field(0),
                choice => Expression::Const(Value::Bool(choice == 1)),
            },
            FieldType::Int => match self.seed.below(2) {
                0 => Expression::Field(1),
                _ => int(i64::try_from(self.seed.below(6)).expect("small") - 1),
            },
            FieldType::Colour => match self.seed.below(2) {
                0 => Expression::Field(2),
                _ => Expression::Const(self.colour()),
            },
            FieldType::Maybe => match self.seed.below(3) {
                0 => Expression::Get(Box::new(Expression::Field(6)), self.names.name_b),
                1 => Expression::Const(Value::Null),
                _ => apply(Operator::SomeOf, vec![self.leaf(FieldType::Colour)]),
            },
            FieldType::Map => Expression::Field(3),
            FieldType::Set => Expression::Field(4),
            FieldType::Sequence => Expression::Field(5),
            FieldType::Record => Expression::Field(6),
            FieldType::Bag => Expression::Field(7),
            FieldType::Item => Expression::Record(vec![
                (self.names.name_y, self.leaf(FieldType::Colour)),
                (
                    self.names.name_x,
                    apply(
                        Operator::Math(Math::Multiply),
                        vec![
                            self.leaf(FieldType::Int),
                            int(i64::try_from(self.seed.below(11)).expect("small")),
                        ],
                    ),
                ),
            ]),
        }
    }

    fn local(&mut self) -> usize {
        let slot = self.next;
        self.next += 1;
        slot
    }

    fn within(
        &mut self,
        slot: usize,
        value_type: FieldType,
        body: FieldType,
        depth: usize,
    ) -> Expression {
        self.locals.push((slot, value_type));
        let made = self.expression(body, depth);
        self.locals.pop();
        made
    }

    fn sweep(&mut self, sweep: Sweep, depth: usize) -> Expression {
        let (source, item, kind) = match self.seed.below(4) {
            0 => (
                self.expression(FieldType::Set, depth),
                FieldType::Colour,
                Shelf::Set,
            ),
            1 => (
                apply(
                    Operator::Map(MapOperator::Keys),
                    vec![self.expression(FieldType::Map, depth)],
                ),
                FieldType::Colour,
                Shelf::Set,
            ),
            2 => (
                self.expression(FieldType::Sequence, depth),
                FieldType::Int,
                Shelf::Sequence,
            ),
            _ => (
                self.expression(FieldType::Bag, depth),
                FieldType::Item,
                Shelf::Set,
            ),
        };
        let slot = self.local();
        let body = self.within(slot, item, FieldType::Bool, depth);
        let body = if item == FieldType::Item && self.seed.below(2) == 0 {
            apply(
                Operator::Order(Order::Less),
                vec![
                    Expression::Get(Box::new(Expression::Local(slot)), self.names.name_x),
                    int(9),
                ],
            )
        } else {
            body
        };
        Expression::Sweep {
            sweep,
            shelf: kind,
            slot,
            source: Box::new(source),
            body: Box::new(body),
        }
    }

    fn expression(&mut self, value_type: FieldType, depth: usize) -> Expression {
        if depth == 0 || self.seed.below(4) == 0 {
            return self.leaf(value_type);
        }
        let less = depth - 1;
        if self.seed.below(8) == 0 {
            let test = self.expression(FieldType::Bool, less);
            let yes = self.expression(value_type, less);
            let no = self.expression(value_type, less);
            return Expression::Choose(Box::new(test), Box::new(yes), Box::new(no));
        }
        if self.seed.below(8) == 0 {
            let held = self.pick(&TYPES);
            let value = self.expression(held, less);
            let slot = self.local();
            let body = self.within(slot, held, value_type, less);
            return Expression::Bind {
                slot,
                value: Box::new(value),
                body: Box::new(body),
            };
        }
        match value_type {
            FieldType::Bool => self.truth(less),
            FieldType::Int => self.number(less),
            FieldType::Colour => apply(
                Operator::Unwrap,
                vec![Expression::Get(
                    Box::new(self.expression(FieldType::Record, less)),
                    self.names.name_b,
                )],
            ),
            FieldType::Maybe => match self.seed.below(2) {
                0 => Expression::Get(
                    Box::new(self.expression(FieldType::Record, less)),
                    self.names.name_b,
                ),
                _ => apply(
                    Operator::SomeOf,
                    vec![self.expression(FieldType::Colour, less)],
                ),
            },
            FieldType::Map => self.map(less),
            FieldType::Set => self.set(less),
            FieldType::Sequence => self.sequence(less),
            FieldType::Record => self.record(less),
            FieldType::Bag => self.bag(less),
            FieldType::Item => self.leaf(FieldType::Item),
        }
    }

    fn truth(&mut self, less: usize) -> Expression {
        match self.seed.below(10) {
            0 | 1 => {
                let compared = self.pick(&TYPES);
                let operator = self.pick(&[Operator::Equal, Operator::Differ]);
                apply(
                    operator,
                    vec![
                        self.expression(compared, less),
                        self.expression(compared, less),
                    ],
                )
            }
            2 => {
                let order = self.pick(&[Order::Less, Order::GreaterOrEqual]);
                apply(
                    Operator::Order(order),
                    vec![
                        self.expression(FieldType::Int, less),
                        self.expression(FieldType::Int, less),
                    ],
                )
            }
            3 => Expression::And(
                Box::new(self.expression(FieldType::Bool, less)),
                Box::new(self.expression(FieldType::Bool, less)),
            ),
            4 => Expression::Or(
                Box::new(self.expression(FieldType::Bool, less)),
                Box::new(self.expression(FieldType::Bool, less)),
            ),
            5 => apply(Operator::Not, vec![self.expression(FieldType::Bool, less)]),
            6 => match self.seed.below(4) {
                0 => apply(
                    Operator::Set(SetOperator::Has),
                    vec![
                        self.expression(FieldType::Set, less),
                        self.expression(FieldType::Colour, less),
                    ],
                ),
                1 => apply(
                    Operator::Map(MapOperator::Has),
                    vec![
                        self.expression(FieldType::Map, less),
                        self.expression(FieldType::Colour, less),
                    ],
                ),
                2 => apply(
                    Operator::Sequence(SequenceOperator::Includes),
                    vec![
                        self.expression(FieldType::Sequence, less),
                        self.expression(FieldType::Int, less),
                    ],
                ),
                _ => apply(
                    Operator::Set(SetOperator::Has),
                    vec![
                        self.expression(FieldType::Bag, less),
                        self.expression(FieldType::Item, less),
                    ],
                ),
            },
            7 => apply(
                Operator::Set(SetOperator::IsSubset),
                vec![
                    self.expression(FieldType::Set, less),
                    self.expression(FieldType::Set, less),
                ],
            ),
            8 => self.sweep(Sweep::Every, less),
            _ => self.sweep(Sweep::Some, less),
        }
    }

    fn number(&mut self, less: usize) -> Expression {
        match self.seed.below(8) {
            0 | 1 => {
                let math = self.pick(&[Math::Add, Math::Subtract, Math::Multiply]);
                apply(
                    Operator::Math(math),
                    vec![
                        self.expression(FieldType::Int, less),
                        self.expression(FieldType::Int, less),
                    ],
                )
            }
            2 => apply(
                Operator::Fit(IntType::U8),
                vec![self.expression(FieldType::Int, less)],
            ),
            3 => apply(
                Operator::Map(MapOperator::MustGet),
                vec![
                    self.expression(FieldType::Map, less),
                    self.expression(FieldType::Colour, less),
                ],
            ),
            4 => apply(
                Operator::Unwrap,
                vec![apply(
                    Operator::Map(MapOperator::Get),
                    vec![
                        self.expression(FieldType::Map, less),
                        self.expression(FieldType::Colour, less),
                    ],
                )],
            ),
            5 => match self.seed.below(3) {
                0 => apply(
                    Operator::Sequence(SequenceOperator::Size),
                    vec![self.expression(FieldType::Sequence, less)],
                ),
                1 => apply(
                    Operator::Set(SetOperator::Size),
                    vec![self.expression(FieldType::Set, less)],
                ),
                _ => apply(
                    Operator::Set(SetOperator::Size),
                    vec![self.expression(FieldType::Bag, less)],
                ),
            },
            6 => Expression::Get(
                Box::new(self.expression(FieldType::Record, less)),
                self.names.name_a,
            ),
            _ => apply(
                Operator::Sequence(SequenceOperator::Nth),
                vec![
                    self.expression(FieldType::Sequence, less),
                    self.expression(FieldType::Int, less),
                ],
            ),
        }
    }

    fn map(&mut self, less: usize) -> Expression {
        match self.seed.below(2) {
            0 => apply(
                Operator::Map(MapOperator::Set),
                vec![
                    self.expression(FieldType::Map, less),
                    self.expression(FieldType::Colour, less),
                    self.expression(FieldType::Int, less),
                ],
            ),
            _ => apply(
                Operator::Map(MapOperator::Delete),
                vec![
                    self.expression(FieldType::Map, less),
                    self.expression(FieldType::Colour, less),
                ],
            ),
        }
    }

    fn set(&mut self, less: usize) -> Expression {
        match self.seed.below(5) {
            0 => {
                let operator = self.pick(&[SetOperator::Add, SetOperator::Delete]);
                apply(
                    Operator::Set(operator),
                    vec![
                        self.expression(FieldType::Set, less),
                        self.expression(FieldType::Colour, less),
                    ],
                )
            }
            1 => {
                let operator = self.pick(&[
                    SetOperator::Union,
                    SetOperator::Intersect,
                    SetOperator::Subtract,
                ]);
                apply(
                    Operator::Set(operator),
                    vec![
                        self.expression(FieldType::Set, less),
                        self.expression(FieldType::Set, less),
                    ],
                )
            }
            2 => apply(
                Operator::Map(MapOperator::Keys),
                vec![self.expression(FieldType::Map, less)],
            ),
            3 => {
                let source = self.expression(FieldType::Set, less);
                let slot = self.local();
                let body = self.within(slot, FieldType::Colour, FieldType::Bool, less);
                Expression::Sweep {
                    sweep: Sweep::Filter,
                    shelf: Shelf::Set,
                    slot,
                    source: Box::new(source),
                    body: Box::new(body),
                }
            }
            _ => {
                let count = self.seed.below(3);
                Expression::SetOf(
                    (0..count)
                        .map(|_| self.expression(FieldType::Colour, less))
                        .collect(),
                )
            }
        }
    }

    fn sequence(&mut self, less: usize) -> Expression {
        match self.seed.below(5) {
            0 => apply(
                Operator::Sequence(SequenceOperator::Push),
                vec![
                    self.expression(FieldType::Sequence, less),
                    self.expression(FieldType::Int, less),
                ],
            ),
            1 => {
                let operator = self.pick(&[SequenceOperator::Shift, SequenceOperator::Pop]);
                apply(
                    Operator::Sequence(operator),
                    vec![self.expression(FieldType::Sequence, less)],
                )
            }
            2 => {
                let source = self.expression(FieldType::Sequence, less);
                let slot = self.local();
                let body = self.within(slot, FieldType::Int, FieldType::Bool, less);
                Expression::Sweep {
                    sweep: Sweep::Filter,
                    shelf: Shelf::Sequence,
                    slot,
                    source: Box::new(source),
                    body: Box::new(body),
                }
            }
            _ => {
                let count = self.seed.below(3);
                Expression::SequenceOf(
                    (0..count)
                        .map(|_| self.expression(FieldType::Int, less))
                        .collect(),
                )
            }
        }
    }

    fn record(&mut self, less: usize) -> Expression {
        match self.seed.below(3) {
            0 => Expression::With(
                Box::new(self.expression(FieldType::Record, less)),
                vec![(self.names.name_a, self.expression(FieldType::Int, less))],
            ),
            1 => Expression::With(
                Box::new(self.expression(FieldType::Record, less)),
                vec![(self.names.name_b, self.expression(FieldType::Maybe, less))],
            ),
            _ => Expression::Record(vec![
                (self.names.name_b, self.expression(FieldType::Maybe, less)),
                (self.names.name_a, self.expression(FieldType::Int, less)),
            ]),
        }
    }

    fn bag(&mut self, less: usize) -> Expression {
        match self.seed.below(3) {
            0 => {
                let operator = self.pick(&[SetOperator::Add, SetOperator::Delete]);
                apply(
                    Operator::Set(operator),
                    vec![
                        self.expression(FieldType::Bag, less),
                        self.leaf(FieldType::Item),
                    ],
                )
            }
            1 => {
                let source = self.expression(FieldType::Bag, less);
                let slot = self.local();
                let body = self.within(slot, FieldType::Item, FieldType::Bool, less);
                Expression::Sweep {
                    sweep: Sweep::Filter,
                    shelf: Shelf::Set,
                    slot,
                    source: Box::new(source),
                    body: Box::new(body),
                }
            }
            _ => Expression::SetOf(vec![self.leaf(FieldType::Item)]),
        }
    }
}

fn fields(names: &Names, symbols: &mut Symbols) -> Vec<Field> {
    let colour = Domain::OneOf(names.colours.clone());
    let small = Domain::Int { low: 0, high: TOP };
    let wider = Domain::Int {
        low: 0,
        high: WIDER,
    };
    let widest = Domain::Int {
        low: 0,
        high: WIDEST,
    };
    let item = Domain::Record(vec![
        (
            names.name_x,
            Domain::Int {
                low: 0,
                high: WIDEST_X,
            },
        ),
        (names.name_y, colour.clone()),
    ]);
    let domains = [
        Domain::Bool,
        small,
        colour.clone(),
        Domain::Map(Box::new(colour.clone()), Box::new(wider.clone())),
        Domain::Set(Box::new(colour.clone())),
        Domain::Sequence {
            item: Box::new(wider),
            max: 3,
        },
        Domain::Record(vec![
            (names.name_a, widest),
            (names.name_b, Domain::Optional(Box::new(colour))),
        ]),
        Domain::Set(Box::new(item)),
    ];
    domains
        .into_iter()
        .enumerate()
        .map(|(at, domain)| {
            let name = format!("f{at}");
            Field {
                symbol: symbols.intern(&name),
                name,
                starts: Vec::new(),
                domain,
                guess: None,
            }
        })
        .collect()
}

fn sample(seed: &mut Seed, names: &Names, value_type: FieldType) -> Value {
    let colour = |seed: &mut Seed| names.colours[seed.below(names.colours.len())].clone();
    let small = |seed: &mut Seed| Value::Int(i64::try_from(seed.below(4)).expect("small"));
    match value_type {
        FieldType::Bool => Value::Bool(seed.below(2) == 0),
        FieldType::Int => small(seed),
        FieldType::Colour => colour(seed),
        FieldType::Map => {
            let mut entries = std::collections::BTreeMap::new();
            for key in &names.colours {
                if seed.below(2) == 0 {
                    entries.insert(key.clone(), small(seed));
                }
            }
            Value::map(entries)
        }
        FieldType::Set => Value::set(
            names
                .colours
                .iter()
                .filter(|_| seed.below(2) == 0)
                .cloned()
                .collect(),
        ),
        FieldType::Sequence => Value::sequence((0..seed.below(4)).map(|_| small(seed)).collect()),
        FieldType::Record => {
            let maybe = if seed.below(3) == 0 {
                Value::Null
            } else {
                colour(seed)
            };
            Value::record(vec![(names.name_a, small(seed)), (names.name_b, maybe)])
        }
        FieldType::Bag => Value::set(
            (0..seed.below(4))
                .map(|_| {
                    let number = i64::try_from(seed.below(10)).expect("small");
                    Value::record(vec![
                        (names.name_x, Value::Int(number)),
                        (names.name_y, colour(seed)),
                    ])
                })
                .collect(),
        ),
        FieldType::Maybe | FieldType::Item => Value::Null,
    }
}

fn input_locals() -> Vec<(usize, FieldType)> {
    vec![
        (COLOUR_INPUT, FieldType::Colour),
        (NUMBER_INPUT, FieldType::Int),
    ]
}

fn random_structured_model(seed: u64) -> (Model, Vec<Vec<Value>>) {
    let mut symbols = Symbols::default();
    let colours: Vec<Value> = ["Red", "Green", "Amber"]
        .iter()
        .map(|name| Value::Str(symbols.intern(name)))
        .collect();
    let names = Names {
        name_a: symbols.intern("a"),
        name_b: symbols.intern("b"),
        name_x: symbols.intern("x"),
        name_y: symbols.intern("y"),
        colours,
    };
    let fields = fields(&names, &mut symbols);
    let mut generator = Gen {
        seed: Seed(seed),
        names: &names,
        locals: input_locals(),
        next: FIRST_LOCAL,
    };
    let actions = (0..3)
        .map(|at| {
            generator.next = FIRST_LOCAL;
            generator.locals = input_locals();
            let guard = generator.expression(FieldType::Bool, 4);
            let mut updates = vec![None; FIELD_TYPES.len()];
            for _ in 0..=generator.seed.below(3) {
                let field = generator.seed.below(FIELD_TYPES.len());
                updates[field] = Some(generator.expression(FIELD_TYPES[field], 4));
            }
            let mut codes =
                Code::together(std::iter::once(guard).chain(updates.iter().flatten().cloned()))
                    .into_iter();
            let guard = codes.next().expect("the guard comes first");
            let updates = updates
                .iter()
                .map(|update| update.as_ref().and_then(|_| codes.next()))
                .collect();
            Action {
                id: format!("act{at}"),
                label: "acts".to_owned(),
                line: 1,
                inputs: vec![
                    Input {
                        name: "colour".to_owned(),
                        slot: COLOUR_INPUT,
                        domain: Domain::OneOf(names.colours.clone()),
                        values: names.colours.clone(),
                    },
                    Input {
                        name: "number".to_owned(),
                        slot: NUMBER_INPUT,
                        domain: Domain::Int { low: 0, high: 1 },
                        values: vec![Value::Int(0), Value::Int(1)],
                    },
                ],
                guard,
                updates,
                slots: SLOTS,
            }
        })
        .collect();
    generator.locals.clear();
    let rules = (0..2)
        .map(|at| {
            generator.next = FIRST_LOCAL;
            Rule {
                id: format!("rule{at}"),
                says: "holds".to_owned(),
                line: 1,
                text: String::new(),
                holds: Code::new(generator.expression(FieldType::Bool, 4)),
                slots: SLOTS,
            }
        })
        .collect();
    generator.next = FIRST_LOCAL;
    let ends = vec![End {
        id: "done".to_owned(),
        says: "done".to_owned(),
        when: Code::new(generator.expression(FieldType::Bool, 2)),
        slots: SLOTS,
    }];
    let mut seed = generator.seed;
    let states = (0..40)
        .map(|_| {
            FIELD_TYPES
                .iter()
                .map(|value_type| sample(&mut seed, &names, *value_type))
                .collect()
        })
        .collect();
    let mut model = model_of(actions);
    model.symbols = symbols;
    model.fields = fields;
    model.rules = rules;
    model.ends = ends;
    (model, states)
}

#[test]
fn random_models_of_maps_sets_sequences_and_records_expand_from_rows_as_the_general_path_does() {
    let mut on_flat = 0;
    for seed in 1..=600 {
        let (model, states) = random_structured_model(0x2545_F491_4F6C_DD1D ^ seed);
        let store = Store::new(&model.fields, 100, Lookup::Presence);
        let slots = store.slots();
        let moves = Move::all(&model, store.layout(), &slots);
        let from_rows = FromRows::of(&model, &store, &slots, &moves);
        on_flat += from_rows
            .flat
            .actions
            .iter()
            .filter(|marks| marks.is_some())
            .count();
        on_flat += from_rows.flat.rules.iter().filter(|on| **on).count();
        let expected = judged(&model, Path::General, Given::ValuesAlone, &states);
        for given in [Given::RowAlone, Given::RowAndValues] {
            let found = judged(&model, Path::FromRows, given, &states);
            let first = found
                .iter()
                .zip(&expected)
                .position(|(one, other)| one != other);
            if let Some(at) = first {
                panic!(
                    "model {seed} with {given:?}, state {:?}:\n{:?}\nagainst\n{:?}\nactions {:?}\nrules {:?}",
                    states[at],
                    found[at],
                    expected[at],
                    model
                        .actions
                        .iter()
                        .map(|action| (
                            action.guard.expression(),
                            action
                                .updates
                                .iter()
                                .map(|update| update.as_ref().map(Code::expression))
                                .collect::<Vec<_>>()
                        ))
                        .collect::<Vec<_>>(),
                    model
                        .rules
                        .iter()
                        .map(|rule| rule.holds.expression())
                        .collect::<Vec<_>>()
                );
            }
        }
    }
    assert!(
        on_flat > 600,
        "many random parts run on the flat machine: {on_flat}"
    );
}

#[test]
fn conditions_compiled_alone_judge_random_rows_as_the_general_path_does() {
    let mut on_flat = 0;
    for seed in 1..=600 {
        let (model, states) = random_structured_model(0x9E37_79B9_7F4A_7C15 ^ seed);
        let store = Store::new(&model.fields, 100, Lookup::Presence);
        let slots = store.slots();
        let conditions: Vec<&Code> = model
            .rules
            .iter()
            .map(|rule| &rule.holds)
            .chain(model.ends.iter().map(|end| &end.when))
            .collect();
        let expressions: Vec<&Expression> =
            conditions.iter().map(|code| code.expression()).collect();
        let flat = Flat::tests(&model, &store.placed(&slots), &expressions);
        let mut machine = flat.machine();
        let mut row = Vec::new();
        for state in &states {
            if !store.encode(state, &mut row) || !flat.load(&mut machine, &row) {
                continue;
            }
            for (position, code) in conditions.iter().enumerate() {
                let Some(quick) = flat.rule(position, &mut machine) else {
                    continue;
                };
                on_flat += 1;
                let mut frame = Frame::new(state, SLOTS);
                assert_eq!(
                    code.truth(&mut frame),
                    Ok(quick),
                    "model {seed}, condition {position} {:?}, state {state:?}",
                    code.expression()
                );
            }
        }
    }
    assert!(
        on_flat > 6_000,
        "many conditions are judged on the flat machine: {on_flat}"
    );
}
