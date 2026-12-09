//! Values supplied when checking rather than by the configuration, such as
//! `--bind GPUS=8` and the contents of a `--bind-file` file. They fill
//! `${NAME}` holes.

use crate::value::{Member, Value, ValueKind};

// ========================================================================
// Constants
// ========================================================================

const NAME_SEPARATOR: char = '.';

// ========================================================================
// Data Structures
// ========================================================================

/// Named values from outside the configuration, in precedence order: the
/// first layer that binds a name wins.
#[derive(Debug, Clone, Default)]
pub struct Bindings {
    layers: Vec<Value>,
}

// ========================================================================
// Bindings
// ========================================================================

impl Bindings {
    /// `layers` are objects whose keys are the bound names, highest
    /// precedence first; a layer that is not an object binds nothing.
    pub fn new(layers: Vec<Value>) -> Self {
        Self { layers }
    }

    /// The value bound to `name` by the first layer that has it; a dotted
    /// name such as `db.host` reads into nested objects.
    pub fn get(&self, name: &str) -> Option<&Value> {
        self.layers.iter().find_map(|layer| {
            name.split(NAME_SEPARATOR).try_fold(layer, |value, key| {
                object_member(value, key).map(|member| &member.value)
            })
        })
    }

    /// Every bound name with its member, once each, in precedence order.
    pub(crate) fn members(&self) -> Vec<(&str, &Member)> {
        let mut members: Vec<(&str, &Member)> = Vec::new();
        for layer in &self.layers {
            let ValueKind::Object(object) = &layer.kind else {
                continue;
            };
            for (name, member) in object.iter() {
                if !members.iter().any(|(seen, _)| *seen == name) {
                    members.push((name, member));
                }
            }
        }
        members
    }
}

fn object_member<'v>(layer: &'v Value, name: &str) -> Option<&'v Member> {
    match &layer.kind {
        ValueKind::Object(object) => object.get(name),
        ValueKind::Annotated(_)
        | ValueKind::Bool(_)
        | ValueKind::Decimal(_)
        | ValueKind::Hole(_)
        | ValueKind::Int(_)
        | ValueKind::List(_)
        | ValueKind::Null
        | ValueKind::Quantity(_)
        | ValueKind::String(_)
        | ValueKind::Symbol(_)
        | ValueKind::Template(_)
        | ValueKind::Typed(_) => None,
    }
}
