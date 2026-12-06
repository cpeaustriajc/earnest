use crate::json::{Definition, Entry, Expression as Quint};
use std::collections::{BTreeSet, HashMap};

struct Walk<'w, 'a> {
    table: &'a HashMap<String, Entry>,
    definitions: &'w HashMap<u64, &'a Definition>,
    entered: BTreeSet<u64>,
    variables: BTreeSet<u64>,
}

impl Walk<'_, '_> {
    fn named(&mut self, id: u64) {
        let Some(entry) = self.table.get(&id.to_string()) else {
            return;
        };
        if entry.kind == "var" {
            self.variables.insert(entry.id);
        } else if let Some(definition) = self.definitions.get(&entry.id)
            && self.entered.insert(definition.id)
        {
            self.expression(&definition.expression);
        }
    }

    fn expression(&mut self, expression: &Quint) {
        match expression {
            Quint::Name { id, .. } => self.named(*id),
            Quint::App { id, arguments, .. } => {
                self.named(*id);
                for argument in arguments {
                    self.expression(argument);
                }
            }
            Quint::Lambda { expression, .. } => self.expression(expression),
            Quint::Let { opdef, expression } => {
                self.expression(&opdef.expression);
                self.expression(expression);
            }
            Quint::Int { .. } | Quint::Bool { .. } | Quint::Str { .. } => {}
        }
    }
}

pub(crate) fn variables_reached<'a>(
    table: &'a HashMap<String, Entry>,
    definitions: &HashMap<u64, &'a Definition>,
    roots: &[&Quint],
) -> BTreeSet<u64> {
    let mut walk = Walk {
        table,
        definitions,
        entered: BTreeSet::new(),
        variables: BTreeSet::new(),
    };
    for root in roots {
        walk.expression(root);
    }
    walk.variables
}

pub(crate) fn definitions_reached<'a>(
    table: &'a HashMap<String, Entry>,
    definitions: &HashMap<u64, &'a Definition>,
    roots: &[&Quint],
) -> BTreeSet<u64> {
    let mut walk = Walk {
        table,
        definitions,
        entered: BTreeSet::new(),
        variables: BTreeSet::new(),
    };
    for root in roots {
        walk.expression(root);
    }
    walk.entered
}
