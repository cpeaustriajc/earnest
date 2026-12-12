use super::{InternTable, RecordValue, Value};
use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::Instant;

#[derive(Clone, Debug)]
pub(crate) struct SimulationTrace {
    pub(crate) initial: Option<Rc<Value>>,
    pub(crate) candidate: Option<Rc<Value>>,
    source: Option<Rc<Value>>,
    level: usize,
    actions: BTreeMap<String, usize>,
    started: Instant,
    pub(crate) generated: usize,
    pub(crate) traces: usize,
    mean: usize,
    squared_deviation: usize,
}

fn record(
    table: &mut InternTable,
    fields: impl IntoIterator<Item = (impl AsRef<str>, Value)>,
) -> Value {
    let (names, values) = fields
        .into_iter()
        .map(|(name, value)| (table.intern(name.as_ref()), value))
        .unzip();
    Value::Record(Rc::new(RecordValue::new(names, values)))
}

fn number(count: usize) -> Value {
    Value::Integer(i32::try_from(count).unwrap_or(i32::MAX))
}

fn increment(counts: &mut BTreeMap<String, usize>, action: Option<&Value>) {
    let name = match action {
        Some(Value::Record(record)) => {
            record
                .names()
                .iter()
                .zip(record.values())
                .find_map(|(key, value)| match value {
                    Value::String(name) if key.content() == "name" => Some(name.content()),
                    _ => None,
                })
        }
        _ => None,
    };
    *counts
        .entry(name.unwrap_or("UnnamedAction").to_owned())
        .or_default() += 1;
}

impl SimulationTrace {
    pub(crate) fn new(initial: Option<Rc<Value>>, started: Instant) -> Self {
        Self {
            initial,
            candidate: None,
            source: None,
            level: 0,
            actions: BTreeMap::new(),
            started,
            generated: 0,
            traces: 0,
            mean: 0,
            squared_deviation: 0,
        }
    }

    pub(crate) fn select(&mut self, level: usize, action: Option<Rc<Value>>) {
        self.level = level;
        if level == 1 {
            self.actions.clear();
        } else {
            increment(&mut self.actions, action.as_deref());
        }
        self.source = action;
    }

    pub(super) fn incoming(&self, level: usize) -> Option<&Value> {
        match level {
            0 => None,
            1 => self.initial.as_deref(),
            _ if level == self.level => self.source.as_deref(),
            _ => self.candidate.as_deref(),
        }
    }

    pub(crate) fn finish(&mut self, depth: usize) {
        let sample = self.level.min(depth);
        let delta = self.mean.abs_diff(sample);
        let change = delta / self.traces.max(1);
        if sample > self.mean {
            self.mean += change;
        } else {
            self.mean -= change;
        }
        self.squared_deviation = self
            .squared_deviation
            .saturating_add(delta.saturating_mul(sample.abs_diff(self.mean)));
    }

    pub(super) fn statistics(&self, level: usize, table: &mut InternTable) -> Value {
        let mut counts = self.actions.clone();
        if level > self.level && level > 1 {
            increment(&mut counts, self.candidate.as_deref());
        }
        let actions = record(
            table,
            counts
                .into_iter()
                .map(|(name, count)| (name, number(count))),
        );
        let behavior = record(table, [("id", number(self.traces)), ("actions", actions)]);
        let empty = Value::Record(Rc::new(RecordValue::new(Vec::new(), Vec::new())));
        let divisor = self.traces.saturating_add(1);
        let variance = self.squared_deviation.saturating_add(divisor / 2) / divisor;
        let duration = i32::try_from(self.started.elapsed().as_secs()).unwrap_or(i32::MAX);
        record(
            table,
            [
                ("traces", number(self.traces)),
                ("duration", Value::Integer(duration)),
                ("generated", number(self.generated)),
                ("behavior", behavior),
                ("worker", Value::Integer(0)),
                ("distinct", Value::Integer(-1)),
                ("distinctvalues", Value::Integer(-1)),
                ("retries", Value::Integer(-1)),
                ("actions", empty),
                ("levelmean", number(self.mean)),
                ("levelvariance", number(variance)),
            ],
        )
    }
}
