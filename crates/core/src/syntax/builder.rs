//! Assembles parsed items into an object. Items whose paths share a prefix
//! merge into nested objects; every other repeat is an error.

use indexmap::IndexMap;
use indexmap::map::Entry;

use crate::value::{Member, Object, Origin, Provenance, Value, ValueKind};

use super::error::{SyntaxError, SyntaxErrorKind};

// ========================================================================
// Data Structures
// ========================================================================

/// A key, or one key of a dotted path, with where it was written.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Label {
    pub(crate) name: String,
    pub(crate) provenance: Provenance,
}

#[derive(Debug, Default)]
pub(crate) struct ObjectBuilder(IndexMap<String, Slot>);

#[derive(Debug)]
enum Slot {
    Group(Group),
    Member(Member),
}

/// An object created implicitly by dotted paths; only further paths
/// through it may extend it.
#[derive(Debug)]
struct Group {
    key_provenance: Provenance,
    slots: ObjectBuilder,
}

// ========================================================================
// Group
// ========================================================================

impl Group {
    fn new(key_provenance: Provenance) -> Self {
        Self {
            key_provenance,
            slots: ObjectBuilder::default(),
        }
    }
}

// ========================================================================
// Label
// ========================================================================

impl Label {
    pub(crate) fn new(name: String, provenance: Provenance) -> Self {
        Self { name, provenance }
    }
}

// ========================================================================
// ObjectBuilder
// ========================================================================

impl ObjectBuilder {
    /// `resource.aws.web { .. }` or `resource.aws.web: v` lands at the path
    /// `name` then `labels`.
    pub(crate) fn insert_at(
        &mut self,
        name: Label,
        labels: Vec<Label>,
        body: Value,
    ) -> Result<(), SyntaxError> {
        self.insert_nested(name, &mut labels.into_iter(), body)
    }

    pub(crate) fn finish(self) -> Object {
        self.0
            .into_iter()
            .map(|(key, slot)| (key, slot.into_member()))
            .collect()
    }

    fn insert_nested(
        &mut self,
        key: Label,
        labels: &mut impl Iterator<Item = Label>,
        body: Value,
    ) -> Result<(), SyntaxError> {
        let Some(label) = labels.next() else {
            return self.insert_member(key, body);
        };
        let group = self.find_or_create_group(key)?;
        group.slots.insert_nested(label, labels, body)
    }

    fn insert_member(&mut self, key: Label, value: Value) -> Result<(), SyntaxError> {
        match self.0.entry(key.name) {
            Entry::Occupied(entry) => Err(duplicate_key(entry.key().clone(), key.provenance)),
            Entry::Vacant(entry) => {
                entry.insert(Slot::Member(Member::new(key.provenance, value)));
                Ok(())
            }
        }
    }

    fn find_or_create_group(&mut self, key: Label) -> Result<&mut Group, SyntaxError> {
        let slot = self
            .0
            .entry(key.name.clone())
            .or_insert_with(|| Slot::Group(Group::new(key.provenance)));
        match slot {
            Slot::Group(group) => Ok(group),
            Slot::Member(_) => Err(duplicate_key(key.name, key.provenance)),
        }
    }
}

fn duplicate_key(name: String, key: Provenance) -> SyntaxError {
    SyntaxError::new(SyntaxErrorKind::DuplicateKey(name), key.span)
}

// ========================================================================
// Slot
// ========================================================================

impl Slot {
    fn into_member(self) -> Member {
        match self {
            Self::Group(group) => {
                let object = ValueKind::Object(group.slots.finish());
                let provenance = group.key_provenance.with_origin(Origin::LabelGroup);
                Member::new(group.key_provenance, Value::new(object, provenance))
            }
            Self::Member(member) => member,
        }
    }
}
