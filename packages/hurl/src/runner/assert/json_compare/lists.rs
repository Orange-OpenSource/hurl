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
use hurl_core::ast::{JsonListElement, SourceInfo};

use super::value::{value_from_expected, value_from_json};
use super::{Mismatch, MismatchKind, compare};
use crate::runner::{RunnerError, VariableSet};

/// Compares two arrays element by element
/// and stops at the first different item
///
/// A different item is:
/// - either a value mismatch
/// - an element missing from the actual array (located on the expected element)
/// - an unexpected actual element (located on the expected array)
pub fn compare_lists(
    path: &str,
    expected_elements: &[JsonListElement],
    actual_elements: &[serde_json::Value],
    source_info: SourceInfo,
    variables: &VariableSet,
) -> Result<Vec<Mismatch>, RunnerError> {
    let count = expected_elements.len().max(actual_elements.len());
    for index in 0..count {
        let element_path = format!("{path}[{index}]");
        let mismatches = match (expected_elements.get(index), actual_elements.get(index)) {
            (Some(expected_element), Some(actual_element)) => compare(
                &element_path,
                &expected_element.value,
                actual_element,
                variables,
            )?,
            (Some(expected_element), None) => vec![Mismatch::new(
                element_path,
                *expected_element.value.source_info(),
                MismatchKind::MissingElement {
                    expected: value_from_expected(&expected_element.value, variables)?,
                },
            )],
            (None, Some(actual_element)) => vec![Mismatch::new(
                element_path,
                source_info,
                MismatchKind::UnexpectedElement {
                    actual: value_from_json(actual_element),
                },
            )],
            (None, None) => unreachable!("index is below the longest array length"),
        };
        if !mismatches.is_empty() {
            return Ok(mismatches);
        }
    }
    Ok(vec![])
}
