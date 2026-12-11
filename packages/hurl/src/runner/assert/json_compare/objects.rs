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
use std::collections::HashSet;

use hurl_core::ast::{JsonObjectElement, SourceInfo};

use super::value::{value_from_expected, value_from_json};
use super::{Mismatch, MismatchKind, compare};
use crate::runner::template::eval_template;
use crate::runner::{RunnerError, VariableSet};

/// Compares two objects key by key
///
/// Missing keys and value mismatches are reported first,
/// then keys present only in the actual object.
pub fn compare_objects(
    path: &str,
    expected_elements: &[JsonObjectElement],
    actual_elements: &serde_json::Map<String, serde_json::Value>,
    source_info: SourceInfo,
    variables: &VariableSet,
) -> Result<Vec<Mismatch>, RunnerError> {
    let mut mismatches = vec![];
    let mut expected_keys = HashSet::new();
    for expected_element in expected_elements {
        let key = eval_template(&expected_element.name, variables)?;
        let key_path = format!("{path}.{key}");
        match actual_elements.get(&key) {
            Some(actual_value) => mismatches.extend(compare(
                &key_path,
                &expected_element.value,
                actual_value,
                variables,
            )?),
            None => mismatches.push(Mismatch::new(
                key_path,
                expected_element.name.source_info,
                MismatchKind::MissingKey {
                    expected: value_from_expected(&expected_element.value, variables)?,
                },
            )),
        }
        expected_keys.insert(key);
    }
    for (key, actual_value) in actual_elements {
        if !expected_keys.contains(key) {
            mismatches.push(Mismatch::new(
                format!("{path}.{key}"),
                source_info,
                MismatchKind::UnexpectedKey {
                    actual: value_from_json(actual_value),
                },
            ));
        }
    }
    Ok(mismatches)
}
