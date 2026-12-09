//! Reading values with a schema's quantity units: a number, a quantity, or a
//! string holding either becomes a measure with its exact base-unit value.

use std::str::FromStr;

use crate::schema::MeasureType;
use crate::value::{BigInt, Decimal, Measure, Quantity, TypedValue, ValueKind};

use super::number::Number;

// ========================================================================
// Constants
// ========================================================================

/// The unit that lets a bare number stand for that many base units.
const BARE_UNIT: &str = "";

// ========================================================================
// Reading
// ========================================================================

/// `value` read with `units`; `None` when its unit is not one of them.
pub(crate) fn read_measure(units: &MeasureType, value: &ValueKind) -> Option<Measure> {
    match value {
        ValueKind::Int(int) => scaled(
            units,
            BARE_UNIT,
            Number::from_int(int.clone()),
            int.to_string(),
        ),
        ValueKind::Decimal(decimal) => scaled(
            units,
            BARE_UNIT,
            Number::from_decimal(decimal),
            decimal.to_string(),
        ),
        ValueKind::Quantity(quantity) => read_quantity(units, quantity),
        ValueKind::String(text) => read_text(units, text),
        ValueKind::Typed(TypedValue::Measure(measure)) => Some(measure.clone()),
        _ => None,
    }
}

/// A quantity read with `units`, as a predicate literal compared with a measure.
pub(crate) fn read_quantity(units: &MeasureType, quantity: &Quantity) -> Option<Measure> {
    let amount = Number::from_int(BigInt::from(quantity.amount()));
    scaled(units, quantity.unit(), amount, quantity.to_string())
}

/// The units a value may be written in, for diagnostics, such as `"", m`.
pub(crate) fn describe_units(units: &MeasureType) -> String {
    let names: Vec<String> = units
        .units
        .keys()
        .map(|unit| {
            if unit.is_empty() {
                "a bare number".to_owned()
            } else {
                format!("`{unit}`")
            }
        })
        .collect();
    names.join(", ")
}

/// Strings arrive from formats without quantities, such as JSON `"500m"`.
fn read_text(units: &MeasureType, text: &str) -> Option<Measure> {
    if let Ok(quantity) = Quantity::from_str(text) {
        return read_quantity(units, &quantity);
    }
    if let Ok(int) = BigInt::from_str(text) {
        return scaled(units, BARE_UNIT, Number::from_int(int), text.to_owned());
    }
    let decimal = Decimal::from_str(text).ok()?;
    scaled(
        units,
        BARE_UNIT,
        Number::from_decimal(&decimal),
        text.to_owned(),
    )
}

fn scaled(units: &MeasureType, unit: &str, amount: Number, written: String) -> Option<Measure> {
    let factor = units.units.get(unit)?;
    let magnitude = amount.mul(&Number::from_decimal(factor)).ok()?;
    Some(Measure::new(magnitude.to_decimal(), written))
}

// ========================================================================
// Tests
// ========================================================================

#[cfg(test)]
mod tests {
    use std::cmp::Ordering;

    use crate::schema::{TypeKind, prelude_type};

    use super::*;

    fn units(name: &str) -> &'static MeasureType {
        let TypeKind::Measure(units) = &prelude_type(name).unwrap().ty.kind else {
            panic!("{name} is a quantity type");
        };
        units
    }

    fn magnitude(name: &str, value: ValueKind) -> Option<String> {
        read_measure(units(name), &value).map(|measure| measure.magnitude().to_string())
    }

    /// Compares exactly, so a magnitude stored as `2e0` equals `2`.
    fn has_magnitude(name: &str, value: ValueKind, expected: &str) -> bool {
        let Some(measure) = read_measure(units(name), &value) else {
            return false;
        };
        let expected = match expected.parse::<BigInt>() {
            Ok(int) => Number::from_int(int),
            Err(_) => Number::from_decimal(&expected.parse().unwrap()),
        };
        Number::from_decimal(measure.magnitude()).compare(&expected) == Ordering::Equal
    }

    #[test]
    fn test_read_measure_scales_each_written_form_exactly() {
        let quantity = |q: &str| ValueKind::Quantity(q.parse().unwrap());
        let text = |t: &str| ValueKind::String(t.to_owned());
        assert!(has_magnitude("K8sCpu", quantity("500m"), "0.5"));
        assert!(has_magnitude("K8sCpu", ValueKind::Int(2.into()), "2"));
        assert!(has_magnitude("K8sCpu", text("250m"), "0.25"));
        assert!(has_magnitude("K8sCpu", text("0.5"), "0.5"));
        assert!(has_magnitude("K8sMemory", quantity("1Gi"), "1073741824"));
        assert!(has_magnitude("Percent", quantity("25%"), "0.25"));
        let measure = read_measure(units("K8sCpu"), &quantity("500m")).unwrap();
        assert_eq!(measure.written(), "500m");
    }

    #[test]
    fn test_read_measure_rejects_units_the_type_lacks() {
        let quantity = |q: &str| ValueKind::Quantity(q.parse().unwrap());
        assert_eq!(magnitude("K8sMemory", quantity("1GiB")), None);
        assert_eq!(magnitude("Percent", ValueKind::Int(25.into())), None);
        assert_eq!(
            magnitude("K8sCpu", ValueKind::String("fast".to_owned())),
            None
        );
    }
}
