/*
 * Hurl (https://hurl.dev)
 * Copyright (C) 2026 Orange
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *          http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 *
 */
use hurl_core::ast::{self, JsonValue, JsonValueKind};

use crate::runner::expr;
use crate::runner::template::eval_template;
use crate::runner::{Number, RunnerError, Value, VariableSet};

pub fn number_from_str(number: &str) -> Number {
    if number.contains(['.', 'e', 'E']) {
        return Number::Float(
            number
                .parse::<f64>()
                .expect("JSON number is representable as f64"),
        );
    }

    if let Ok(number) = number.parse::<i64>() {
        Number::Integer(number)
    } else {
        Number::BigInteger(number.to_string())
    }
}

pub fn value_from_json(value: &serde_json::Value) -> Value {
    match value {
        serde_json::Value::Null => Value::Null,
        serde_json::Value::Bool(value) => Value::Bool(*value),
        serde_json::Value::Number(value) => Value::Number(number_from_str(&value.to_string())),
        serde_json::Value::String(value) => Value::String(value.clone()),
        serde_json::Value::Array(values) => {
            Value::List(values.iter().map(value_from_json).collect())
        }
        serde_json::Value::Object(values) => Value::Object(
            values
                .iter()
                .map(|(key, value)| (key.clone(), value_from_json(value)))
                .collect(),
        ),
    }
}

pub fn value_from_expected(
    expected: &JsonValue,
    variables: &VariableSet,
) -> Result<Value, RunnerError> {
    let value = match expected.kind() {
        JsonValueKind::Placeholder(placeholder) => expr::eval(&placeholder.expr, variables)?,
        JsonValueKind::String(template) => Value::String(eval_template(template, variables)?),
        JsonValueKind::Number(number) => Value::Number(match number {
            ast::Number::Float(value) => Number::Float(value.as_f64()),
            ast::Number::Integer(value) => Number::Integer(value.as_i64()),
            ast::Number::BigInteger(value) => Number::BigInteger(value.clone()),
        }),
        JsonValueKind::Boolean(value) => Value::Bool(*value),
        JsonValueKind::Null => Value::Null,
        JsonValueKind::List { elements, .. } => Value::List(
            elements
                .iter()
                .map(|element| value_from_expected(&element.value, variables))
                .collect::<Result<_, _>>()?,
        ),
        JsonValueKind::Object { elements, .. } => Value::Object(
            elements
                .iter()
                .map(|element| {
                    Ok((
                        eval_template(&element.name, variables)?,
                        value_from_expected(&element.value, variables)?,
                    ))
                })
                .collect::<Result<_, RunnerError>>()?,
        ),
    };
    Ok(value)
}
