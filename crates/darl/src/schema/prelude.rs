//! Standard types every schema can use without declaring them: quantity
//! types whose units come from widely used conventions.

use std::sync::OnceLock;

use indexmap::IndexMap;

use crate::value::{BigInt, Decimal, Span};

use super::types::{MeasureType, TypeDecl, TypeExpr, TypeKind};

// ========================================================================
// Constants
// ========================================================================

/// Name, then each unit with its factor in the base unit, written exactly.
const PRELUDE: [(&str, &[(&str, &str)]); 3] = [
    ("Percent", &[("%", "0.01")]),
    ("K8sCpu", &[("", "1"), ("m", "0.001")]),
    (
        "K8sMemory",
        &[
            ("", "1"),
            ("k", "1000"),
            ("M", "1000000"),
            ("G", "1000000000"),
            ("T", "1000000000000"),
            ("P", "1000000000000000"),
            ("Ki", "1024"),
            ("Mi", "1048576"),
            ("Gi", "1073741824"),
            ("Ti", "1099511627776"),
            ("Pi", "1125899906842624"),
        ],
    ),
];

// ========================================================================
// Lookup
// ========================================================================

/// The standard type named `name`; a schema's own declarations take precedence.
pub fn prelude_type(name: &str) -> Option<&'static TypeDecl> {
    prelude().get(name)
}

/// The names of every standard type.
pub fn prelude_names() -> impl Iterator<Item = &'static str> {
    prelude().keys().map(String::as_str)
}

fn prelude() -> &'static IndexMap<String, TypeDecl> {
    static TYPES: OnceLock<IndexMap<String, TypeDecl>> = OnceLock::new();
    TYPES.get_or_init(|| {
        PRELUDE
            .iter()
            .map(|(name, units)| {
                let units = units
                    .iter()
                    .map(|(unit, factor)| ((*unit).to_owned(), exact(factor)))
                    .collect();
                let ty = TypeExpr::new(TypeKind::Measure(MeasureType { units }), Span::default());
                let decl = TypeDecl {
                    name_span: Span::default(),
                    ty,
                };
                ((*name).to_owned(), decl)
            })
            .collect()
    })
}

/// Reads a factor written as an integer or a decimal.
fn exact(text: &str) -> Decimal {
    text.parse().unwrap_or_else(|_| {
        let int: BigInt = text.parse().expect("prelude factors are numbers");
        Decimal::new(int, 0)
    })
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_prelude_holds_exact_factors() {
        let TypeKind::Measure(memory) = &prelude_type("K8sMemory").unwrap().ty.kind else {
            panic!("K8sMemory is a quantity type");
        };
        assert_eq!(
            memory.units["Gi"],
            Decimal::new(BigInt::from(1_073_741_824u64), 0)
        );
        let TypeKind::Measure(cpu) = &prelude_type("K8sCpu").unwrap().ty.kind else {
            panic!("K8sCpu is a quantity type");
        };
        assert_eq!(cpu.units["m"].to_string(), "0.001");
        assert!(prelude_type("Nope").is_none());
    }
}
