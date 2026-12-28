// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Joystery Ltd

//! The tolerant reader. A field that is missing or null reads as the empty value of its type, and one that nobody knows
//! is kept in `extra`. A field of another type than expected is noted as wrong: that makes the result of a call an
//! error, while in what the API says about an error the field is passed over.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::{Ask, AskChange, AskDetails};

/// A type that can be read from the JSON of the API.
pub(crate) trait Read: Sized {
    /// What a missing value reads as.
    fn empty() -> Self;

    /// Reads a value. `None` says that it has another type. An object with a wrong field is still read, and the field
    /// is noted in `wrong`.
    fn read(value: Value, wrong: &mut bool) -> Option<Self>;
}

/// Reads the object in the body of an answer. `None` when it is none, or when a field has another type.
pub(crate) fn object<T: Read>(body: &[u8]) -> Option<T> {
    let mut wrong = false;
    let object = T::read(serde_json::from_slice(body).ok()?, &mut wrong)?;
    (!wrong).then_some(object)
}

/// Reads what can be read of an object, and passes over the fields of another type.
pub(crate) fn passing_over<T: Read>(value: Value) -> Option<T> {
    T::read(value, &mut false)
}

/// Reads what can be read of an ask that is a part of something else, and passes over the fields of another type. Details
/// that are half read could stand for something the ask did not show, so it has none then, and its yes is for nothing.
pub(crate) fn ask_inside(value: Value) -> Option<Ask> {
    let is_wrong = is_wrong::<AskDetails>(value.get("details")) || is_wrong::<AskChange>(value.get("changed"));
    let ask: Ask = passing_over(value)?;
    Some(if is_wrong { Ask { details: None, ..ask } } else { ask })
}

fn is_wrong<T: Read>(value: Option<&Value>) -> bool {
    let mut wrong = false;
    let is_missing = value.is_none_or(Value::is_null);
    !is_missing && (value.cloned().and_then(|value| T::read(value, &mut wrong)).is_none() || wrong)
}

/// The fields of an object, taken out one by one.
pub(crate) struct Fields<'a> {
    left: Map<String, Value>,
    wrong: &'a mut bool,
}

impl<'a> Fields<'a> {
    fn of(left: Map<String, Value>, wrong: &'a mut bool) -> Self {
        Self { left, wrong }
    }

    pub(crate) fn take<T: Read>(&mut self, name: &str) -> T {
        match self.left.remove(name) {
            None | Some(Value::Null) => T::empty(),
            Some(value) => T::read(value, self.wrong).unwrap_or_else(|| {
                *self.wrong = true;
                T::empty()
            }),
        }
    }

    /// The fields nobody took.
    pub(crate) fn rest(self) -> Map<String, Value> {
        self.left
    }
}

/// A struct whose fields are read from an object.
pub(crate) trait Object: Sized {
    fn from_fields(fields: Fields<'_>) -> Self;
}

impl<T: Object> Read for T {
    fn empty() -> Self {
        Self::from_fields(Fields::of(Map::new(), &mut false))
    }

    fn read(value: Value, wrong: &mut bool) -> Option<Self> {
        match value {
            Value::Object(fields) => Some(Self::from_fields(Fields::of(fields, wrong))),
            _ => None,
        }
    }
}

/// Makes a struct readable: its fields, with the name of the API where that is another one. `extra` keeps the fields
/// nobody knows, and `replayed` is set by the call.
macro_rules! readable {
    ($type:ident $(<$item:ident>)? { $($field:ident $(= $name:literal)?),* $(,)? } $($own:ident)*) => {
        impl $(<$item: $crate::read::Read>)? $crate::read::Object for $type $(<$item>)? {
            fn from_fields(mut fields: $crate::read::Fields<'_>) -> Self {
                Self {
                    $($field: fields.take($crate::read::readable!(@name $field $($name)?)),)*
                    $($own: $crate::read::readable!(@own $own fields),)*
                }
            }
        }
    };
    (@name $field:ident) => { stringify!($field) };
    (@name $field:ident $name:literal) => { $name };
    (@own extra $fields:ident) => { $fields.rest() };
    (@own replayed $fields:ident) => { false };
}
pub(crate) use readable;

impl Read for String {
    fn empty() -> Self {
        Self::new()
    }

    fn read(value: Value, _: &mut bool) -> Option<Self> {
        match value {
            Value::String(text) => Some(text),
            _ => None,
        }
    }
}

impl Read for i64 {
    fn empty() -> Self {
        0
    }

    fn read(value: Value, _: &mut bool) -> Option<Self> {
        value.as_i64().or_else(|| written_as_fraction(&value))
    }
}

/// A whole number may be written as `3.0`. One that is out of range is no number here.
fn written_as_fraction(value: &Value) -> Option<i64> {
    let number = value.as_f64().filter(|number| number.fract() == 0.0)?;
    format!("{number:.0}").parse().ok()
}

impl Read for bool {
    fn empty() -> Self {
        false
    }

    fn read(value: Value, _: &mut bool) -> Option<Self> {
        value.as_bool()
    }
}

/// Free data, where null is a value like any other.
impl Read for Map<String, Value> {
    fn empty() -> Self {
        Self::new()
    }

    fn read(value: Value, _: &mut bool) -> Option<Self> {
        match value {
            Value::Object(entries) => Some(entries),
            _ => None,
        }
    }
}

impl<T: Read> Read for Option<T> {
    fn empty() -> Self {
        None
    }

    fn read(value: Value, wrong: &mut bool) -> Option<Self> {
        T::read(value, wrong).map(Some)
    }
}

/// One entry that is null or of another type makes the whole list wrong: without it, an answer of two options could
/// read as one of them.
impl<T: Read> Read for Vec<T> {
    fn empty() -> Self {
        Self::new()
    }

    fn read(value: Value, wrong: &mut bool) -> Option<Self> {
        match value {
            Value::Array(items) => items.into_iter().map(|item| T::read(item, wrong)).collect(),
            _ => None,
        }
    }
}

/// As for a list, a wrong entry makes the whole map wrong.
impl<T: Read> Read for BTreeMap<String, T> {
    fn empty() -> Self {
        Self::new()
    }

    fn read(value: Value, wrong: &mut bool) -> Option<Self> {
        match value {
            Value::Object(entries) => {
                entries.into_iter().map(|(name, entry)| Some((name, T::read(entry, wrong)?))).collect()
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{object, passing_over};
    use crate::{Ask, AskStatus, Page, Post, Problem};

    #[test]
    fn names_are_compared_exactly_and_unknown_fields_are_kept() {
        let body = br#"{"id":"a","ID":"other","questions":[{},{"key":"k","new":1}],"answer":null,"new":{"x":1}}"#;
        let ask: Ask = object(body).unwrap();
        assert_eq!((ask.id.as_str(), ask.questions.len(), ask.answer), ("a", 2, None));
        assert_eq!(json!(ask.extra), json!({"ID": "other", "new": {"x": 1}}));
    }

    #[test]
    fn what_is_missing_is_empty() {
        let post: Post = object(b"{}").unwrap();
        assert_eq!(
            (post.id.as_str(), post.priority.as_str(), post.sender.name.as_str(), post.revision),
            ("", "", "", 0)
        );
        assert!(post.links.is_empty() && post.text.is_none() && post.extra.is_empty());
        let page: Page<Post> = object(b"{}").unwrap();
        assert!(page.data.is_empty() && page.next_cursor.is_none());
    }

    #[test]
    fn what_is_no_object_is_refused() {
        for body in ["", "null", "[]", "\"text\"", "{} {}", r#"{"id":1}"#, r#"{"tags":"x"}"#, r#"{"dry_run":"no"}"#] {
            assert_eq!(object::<Ask>(body.as_bytes()), None, "{body}");
        }
    }

    #[test]
    fn a_whole_number_may_be_written_as_a_fraction() {
        for (text, number) in [
            ("3", 3),
            ("3.0", 3),
            ("-3.00", -3),
            ("-0.0", 0),
            ("3e2", 300),
            ("9223372036854775807", i64::MAX),
            ("-9223372036854775808.0", i64::MIN),
        ] {
            let post: Post = object(format!(r#"{{"revision":{text}}}"#).as_bytes()).unwrap();
            assert_eq!(post.revision, number, "{text}");
        }
        for text in ["3.5", "-0.1", "9223372036854775808", "9223372036854775808.0", "1e300", "\"3\"", "true"] {
            assert_eq!(object::<Post>(format!(r#"{{"revision":{text}}}"#).as_bytes()), None, "{text}");
        }
        let ask: Ask = object(br#"{"metadata":{"a":3.0}}"#).unwrap();
        assert_eq!(json!(ask.metadata).to_string(), r#"{"a":3.0}"#); // free data stays as it came
    }

    #[test]
    fn a_wrong_entry_makes_the_whole_field_wrong() {
        for field in [
            json!({"answer": {"answers": {"confirm": {"options": ["approve", null]}}}}),
            json!({"answer": {"answers": {"confirm": {"options": ["approve", 7]}}}}),
            json!({"answer": {"answers": {"confirm": {"options": ["approve"]}, "other": null}}}),
            json!({"answer": {"answers": {"confirm": {"options": ["approve"]}, "other": "x"}}}),
            json!({"answer": {"answers": [{"options": ["approve"]}]}}),
            json!({"tags": ["a", null]}),
            json!({"questions": [null]}),
            json!({"questions": [{"key": "confirm", "options": [null]}]}),
        ] {
            assert_eq!(object::<Ask>(field.to_string().as_bytes()), None, "{field}");
            let ask: Ask = passing_over(field.clone()).unwrap();
            let options = ask.answer.and_then(|a| a.answers.get("confirm").cloned()).and_then(|v| v.options);
            assert_eq!(options, None, "{field}");
        }
    }

    #[test]
    fn free_data_may_hold_null() {
        let ask: Ask = object(br#"{"metadata":{"a":null,"b":[null]},"status":"new"}"#).unwrap();
        assert_eq!(json!(ask.metadata), json!({"a": null, "b": [null]}));
        assert_eq!(ask.status, AskStatus::Unknown("new".to_owned()));
    }

    #[test]
    fn a_problem_passes_over_wrong_fields() {
        let problem: Problem = passing_over(json!({
            "code": "x", "title": "X", "status": "409", "scope": "global", "limit": "many", "detail": 7,
            "errors": [{"field": 1, "code": "c"}], "ask": {"id": "a", "tags": [1]},
        }))
        .unwrap();
        assert_eq!((problem.code.as_str(), problem.status, problem.scope.as_deref()), ("x", 0, Some("global")));
        assert_eq!((problem.limit, problem.detail), (None, None));
        let errors = problem.errors.unwrap();
        assert_eq!((errors[0].field.as_str(), errors[0].code.as_str()), ("", "c"));
        let ask = problem.ask.unwrap();
        assert_eq!((ask.id.as_str(), ask.tags.len()), ("a", 0));
    }
}
