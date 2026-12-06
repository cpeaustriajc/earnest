use crate::json::{Compiled, Declaration, Expression as Quint};
use earnest_value::{Notation, Quint as Shapes};

const RECORD: &str = "Rec";
const VARIANT_FIELDS: [&str; 2] = ["tag", "value"];

#[derive(Default)]
struct Written {
    like_a_tuple: bool,
    like_a_variant: bool,
}

fn is_tuple_item(name: &str) -> bool {
    name.strip_prefix('_').is_some_and(|digits| {
        !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn look(expression: &Quint, written: &mut Written) {
    match expression {
        Quint::App {
            opcode, arguments, ..
        } => {
            if opcode == RECORD {
                let names: Vec<&str> = arguments
                    .iter()
                    .step_by(2)
                    .filter_map(|each| match each {
                        Quint::Str { value } => Some(value.as_str()),
                        _ => None,
                    })
                    .collect();
                written.like_a_tuple |= names.iter().all(|name| is_tuple_item(name));
                let mut sorted = names.clone();
                sorted.sort_unstable();
                written.like_a_variant |= sorted == VARIANT_FIELDS;
            }
            for each in arguments {
                look(each, written);
            }
        }
        Quint::Lambda { expression, .. } => look(expression, written),
        Quint::Let { opdef, expression } => {
            look(&opdef.expression, written);
            look(expression, written);
        }
        Quint::Int { .. } | Quint::Bool { .. } | Quint::Str { .. } | Quint::Name { .. } => {}
    }
}

pub(crate) fn notation(compiled: &Compiled) -> Notation {
    let mut written = Written::default();
    for module in &compiled.modules {
        for declaration in &module.declarations {
            if let Declaration::Definition(definition) = declaration {
                look(&definition.expression, &mut written);
            }
        }
    }
    Notation::Quint(Shapes {
        tuples: !written.like_a_tuple,
        variants: !written.like_a_variant,
    })
}
