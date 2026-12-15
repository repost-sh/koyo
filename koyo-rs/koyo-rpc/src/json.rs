//! JSON, as `google.protobuf.Value` carries it: what a page's script answers, a tool's input, a
//! CLI's report. Its numbers are doubles, as JavaScript's are; one with no fraction reads back as
//! the integer JSON writes it as, and one a double can't hold is null, as `JSON.stringify` writes
//! it.

use prost_types::value::Kind;
use prost_types::{ListValue, Struct};
use serde_json::{Map, Number, Value};

/// `value` as the wire carries it.
pub fn to_wire(value: Value) -> prost_types::Value {
    let kind = match value {
        Value::Null => Kind::NullValue(0),
        Value::Bool(bool) => Kind::BoolValue(bool),
        Value::Number(number) => number
            .as_f64()
            .map_or(Kind::NullValue(0), Kind::NumberValue),
        Value::String(text) => Kind::StringValue(text),
        Value::Array(values) => Kind::ListValue(ListValue {
            values: values.into_iter().map(to_wire).collect(),
        }),
        Value::Object(fields) => Kind::StructValue(Struct {
            fields: fields
                .into_iter()
                .map(|(name, value)| (name, to_wire(value)))
                .collect(),
        }),
    };
    prost_types::Value { kind: Some(kind) }
}

/// The JSON `value` carries: null for a number JSON can't hold.
pub fn from_wire(value: prost_types::Value) -> Value {
    match value.kind {
        None | Some(Kind::NullValue(_)) => Value::Null,
        Some(Kind::BoolValue(bool)) => Value::Bool(bool),
        Some(Kind::NumberValue(number)) => number_of(number),
        Some(Kind::StringValue(text)) => Value::String(text),
        Some(Kind::ListValue(list)) => {
            Value::Array(list.values.into_iter().map(from_wire).collect())
        }
        Some(Kind::StructValue(fields)) => Value::Object(
            (fields.fields.into_iter())
                .map(|(name, value)| (name, from_wire(value)))
                .collect::<Map<_, _>>(),
        ),
    }
}

/// `number` as JSON writes it: an integer when it's whole and within what JSON integers hold.
fn number_of(number: f64) -> Value {
    let within = (i64::MIN as f64..i64::MAX as f64).contains(&number);
    if number.fract() == 0.0 && within {
        return Value::Number(Number::from(number as i64));
    }
    Number::from_f64(number).map_or(Value::Null, Value::Number)
}
