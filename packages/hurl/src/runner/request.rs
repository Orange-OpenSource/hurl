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
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose;
use hurl_core::ast::Body as AstBody;
use hurl_core::ast::Method as AstMethod;
use hurl_core::ast::{Bytes, MultilineString, MultilineStringKind, Request, Template};

use crate::http::{
    AUTHORIZATION, Body, Header, HeaderVec, Method, Param, RequestCookie, RequestSpec, Url,
    UrlError,
};
use crate::util::path::ContextDir;

use super::body;
use super::error::{RunnerError, RunnerErrorKind};
use super::multipart;
use super::template;
use super::variable::VariableSet;

/// Transforms an AST `request` to a spec request given a set of `variables`.
///
/// Headers can come from the Hurl AST (i.e. the `request` instance), but users can also
/// provide additional `option_headers` (for instance, from the command line using `--header`).
/// Like headers, cookies can come from the Hurl AST, but users can also add optional `option_cookies`
/// (for instance, from the command line using `--cookie`).
pub fn eval_request(
    request: &Request,
    option_headers: &HeaderVec,
    option_cookies: &[RequestCookie],
    variables: &VariableSet,
    context_dir: &ContextDir,
) -> Result<RequestSpec, RunnerError> {
    let method = eval_method(&request.method);
    let url = eval_url(&request.url, variables)?;

    // Headers
    let mut headers = HeaderVec::new();
    for header in &request.headers {
        let name = template::eval_template(&header.key, variables)?;
        let value = template::eval_template(&header.value, variables)?;
        let header = Header::new(&name, &value);
        headers.push(header);
    }
    headers.extend(option_headers);

    // Basic auth
    if let Some(kv) = &request.basic_auth() {
        let name = template::eval_template(&kv.key, variables)?;
        let value = template::eval_template(&kv.value, variables)?;
        let user_password = format!("{name}:{value}");
        let user_password = user_password.as_bytes();
        let authorization = general_purpose::STANDARD.encode(user_password);
        let value = format!("Basic {authorization}");
        let header = Header::new(AUTHORIZATION, &value);
        headers.push(header);
    }

    // Query string params
    let mut querystring = vec![];
    for param in request.querystring_params() {
        let name = template::eval_template(&param.key, variables)?;
        let value = template::eval_template(&param.value, variables)?;
        let param = Param { name, value };
        querystring.push(param);
    }

    // Form params
    let mut form = vec![];
    for param in request.form_params() {
        let name = template::eval_template(&param.key, variables)?;
        let value = template::eval_template(&param.value, variables)?;
        let param = Param { name, value };
        form.push(param);
    }

    // Cookies: they come from the command line using `--cookie` and from the AST in `request`.
    // We give priority to the AST, so we load the cookies from the AST, and add remaining optional
    // cookies.
    let mut cookies = vec![];
    for cookie in request.cookies() {
        let name = template::eval_template(&cookie.name, variables)?;
        let value = template::eval_template(&cookie.value, variables)?;
        let cookie = RequestCookie::new(&name, &value);
        cookies.push(cookie);
    }
    for cookie in option_cookies {
        if !cookies.iter().any(|c| c.name == cookie.name) {
            cookies.push(cookie.clone());
        }
    }

    let body = match &request.body {
        Some(body) => body::eval_body(body, variables, context_dir)?,
        None => Body::Binary(vec![]),
    };

    let mut multipart = vec![];
    for multipart_param in request.multipart_form_data() {
        let param = multipart::eval_multipart_param(multipart_param, variables, context_dir)?;
        multipart.push(param);
    }

    let implicit_content_type = if !form.is_empty() {
        Some("application/x-www-form-urlencoded".to_string())
    } else if !multipart.is_empty() {
        Some("multipart/form-data".to_string())
    } else if let Some(AstBody {
        value:
            Bytes::Json { .. }
            | Bytes::MultilineString(MultilineString {
                kind: MultilineStringKind::GraphQl(..),
                ..
            })
            | Bytes::MultilineString(MultilineString {
                kind: MultilineStringKind::Json(..),
                ..
            }),
        ..
    }) = request.body
    {
        Some("application/json".to_string())
    } else if let Some(AstBody {
        value:
            Bytes::Xml { .. }
            | Bytes::MultilineString(MultilineString {
                kind: MultilineStringKind::Xml(..),
                ..
            }),
        ..
    }) = request.body
    {
        Some("application/xml".to_string())
    } else {
        None
    };

    Ok(RequestSpec {
        method,
        url,
        headers,
        querystring,
        form,
        multipart,
        cookies,
        body,
        implicit_content_type,
    })
}

fn eval_url(url_template: &Template, variables: &VariableSet) -> Result<Url, RunnerError> {
    let url = template::eval_template(url_template, variables)?;
    let url = Url::from_str(&url);
    match url {
        Ok(u) => Ok(u),
        Err(UrlError { url, reason }) => {
            let source_info = url_template.source_info;
            let runner_error_kind = RunnerErrorKind::InvalidUrl {
                url,
                message: reason,
            };
            Err(RunnerError::new(source_info, runner_error_kind, false))
        }
    }
}

/// Experimental feature `@cookie_storage_add`.
///
/// Returns the string used to set a new cookie in the cookie store.
pub fn get_cmd_cookie_storage_set(request: &Request) -> Option<String> {
    for line_terminator in request.line_terminators.iter() {
        if let Some(s) = &line_terminator.comment
            && let Some(s) = s.value.trim_start().strip_prefix("@cookie_storage_set:")
        {
            return Some(s.trim().to_string());
        }
    }
    None
}

/// Experimental feature `@cookie_storage_clear`.
///
/// Returns `true` if the cookie storage should be cleared, `false` otherwise.
pub fn get_cmd_cookie_storage_clear(request: &Request) -> bool {
    for line_terminator in request.line_terminators.iter() {
        if let Some(s) = &line_terminator.comment
            && s.value.trim_start().starts_with("@cookie_storage_clear")
        {
            return true;
        }
    }
    false
}

fn eval_method(method: &AstMethod) -> Method {
    Method(method.to_string())
}

#[cfg(test)]
mod tests {
    use hurl_core::ast::{
        Comment, Expr, ExprKind, KeyValue, LineTerminator, Placeholder, Section, SectionValue,
        SourceInfo, TemplateElement, Variable, Whitespace,
    };
    use hurl_core::reader::Pos;
    use hurl_core::types::ToSource;

    use super::super::error::RunnerErrorKind;
    use std::path::Path;

    use super::*;
    use crate::http;
    use crate::runner::Value;

    /// Returns a context directory with a `current_dir` and a `base_dir`, without any additional
    /// allowed paths.
    fn new_context_dir(current_dir: &str, base_dir: &str) -> ContextDir {
        ContextDir::new(Path::new(current_dir), Path::new(base_dir), &[], &[])
    }

    fn whitespace() -> Whitespace {
        Whitespace {
            value: String::from(" "),
            source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
        }
    }

    fn hello_request() -> Request {
        let line_terminator = LineTerminator {
            space0: whitespace(),
            comment: None,
            newline: whitespace(),
        };
        Request {
            line_terminators: vec![],
            space0: whitespace(),
            method: AstMethod::new("GET"),
            space1: whitespace(),
            url: Template::new(
                None,
                vec![
                    TemplateElement::Placeholder(Placeholder {
                        space0: whitespace(),
                        expr: Expr {
                            kind: ExprKind::Variable(Variable {
                                name: "base_url".to_string(),
                                source_info: SourceInfo::new(Pos::new(1, 7), Pos::new(1, 15)),
                            }),
                            source_info: SourceInfo::new(Pos::new(1, 7), Pos::new(1, 15)),
                        },
                        space1: whitespace(),
                    }),
                    TemplateElement::String {
                        value: "/hello".to_string(),
                        source: "/hello".to_source(),
                    },
                ],
                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
            ),
            line_terminator0: line_terminator,
            headers: vec![],
            sections: vec![],
            body: None,
            source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
        }
    }

    fn simple_key_value(key: Template, value: Template) -> KeyValue {
        let line_terminator = LineTerminator {
            space0: whitespace(),
            comment: None,
            newline: whitespace(),
        };
        KeyValue {
            line_terminators: vec![],
            space0: whitespace(),
            key,
            space1: whitespace(),
            space2: whitespace(),
            value,
            line_terminator0: line_terminator,
        }
    }

    fn query_request() -> Request {
        let line_terminator = LineTerminator {
            space0: whitespace(),
            comment: None,
            newline: whitespace(),
        };
        Request {
            line_terminators: vec![],
            space0: whitespace(),
            method: AstMethod::new("GET"),
            space1: whitespace(),
            url: Template::new(
                None,
                vec![TemplateElement::String {
                    value: "http://localhost:8000/querystring-params".to_string(),
                    source: "http://localhost:8000/querystring-params".to_source(),
                }],
                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
            ),
            line_terminator0: line_terminator.clone(),
            headers: vec![],
            sections: vec![Section {
                line_terminators: vec![],
                space0: whitespace(),
                line_terminator0: line_terminator,
                value: SectionValue::QueryParams(
                    vec![
                        simple_key_value(
                            Template::new(
                                None,
                                vec![TemplateElement::String {
                                    value: "param1".to_string(),
                                    source: "param1".to_source(),
                                }],
                                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
                            ),
                            Template::new(
                                None,
                                vec![TemplateElement::Placeholder(Placeholder {
                                    space0: whitespace(),
                                    expr: Expr {
                                        kind: ExprKind::Variable(Variable {
                                            name: "param1".to_string(),
                                            source_info: SourceInfo::new(
                                                Pos::new(1, 7),
                                                Pos::new(1, 15),
                                            ),
                                        }),
                                        source_info: SourceInfo::new(
                                            Pos::new(1, 7),
                                            Pos::new(1, 15),
                                        ),
                                    },
                                    space1: whitespace(),
                                })],
                                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
                            ),
                        ),
                        simple_key_value(
                            Template::new(
                                None,
                                vec![TemplateElement::String {
                                    value: "param2".to_string(),
                                    source: "param2".to_source(),
                                }],
                                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
                            ),
                            Template::new(
                                None,
                                vec![TemplateElement::String {
                                    value: "a b".to_string(),
                                    source: "a b".to_source(),
                                }],
                                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
                            ),
                        ),
                    ],
                    false,
                ),
                source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
            }],
            body: None,
            source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
        }
    }

    #[test]
    fn test_error_variable() {
        let variables = VariableSet::new();
        let headers = HeaderVec::new();
        let cookies = vec![];
        let error = eval_request(
            &hello_request(),
            &headers,
            &cookies,
            &variables,
            &new_context_dir("/home", ""),
        )
        .err()
        .unwrap();
        assert_eq!(
            error.source_info,
            SourceInfo::new(Pos::new(1, 7), Pos::new(1, 15))
        );
        assert_eq!(
            error.kind,
            RunnerErrorKind::TemplateVariableNotDefined {
                name: String::from("base_url")
            }
        );
    }

    #[test]
    fn test_hello_request() {
        let mut variables = VariableSet::new();
        let headers = HeaderVec::new();
        let cookies = vec![];
        variables.insert(
            String::from("base_url"),
            Value::String(String::from("http://localhost:8000")),
        );
        let http_request = eval_request(
            &hello_request(),
            &headers,
            &cookies,
            &variables,
            &new_context_dir("/home", ""),
        )
        .unwrap();
        assert_eq!(http_request, http::hello_http_request());
    }

    #[test]
    fn test_query_request() {
        let mut variables = VariableSet::new();
        let headers = HeaderVec::new();
        let cookies = vec![];
        variables.insert(
            String::from("param1"),
            Value::String(String::from("value1")),
        );
        let http_request = eval_request(
            &query_request(),
            &headers,
            &cookies,
            &variables,
            &new_context_dir("/home", ""),
        )
        .unwrap();
        assert_eq!(http_request, http::query_http_request());
    }

    /// Parses a Hurl `content` and returns its first request.
    fn parse_request(content: &str) -> Request {
        let hurl_file = hurl_core::parser::parse_hurl_file(content).unwrap();
        hurl_file.entries[0].request.clone()
    }

    fn eval_cookies(content: &str, option_cookies: &[RequestCookie]) -> Vec<RequestCookie> {
        let request = parse_request(content);
        let variables = VariableSet::new();
        let headers = HeaderVec::new();
        eval_request(
            &request,
            &headers,
            option_cookies,
            &variables,
            &new_context_dir("/home", ""),
        )
        .unwrap()
        .cookies
    }

    #[test]
    fn test_eval_cookies_without_option_cookies() {
        let content = "\
GET http://localhost:8000/hello
[Cookies]
fruit: lemon
";
        assert_eq!(
            eval_cookies(content, &[]),
            vec![RequestCookie::new("fruit", "lemon")]
        );
    }

    #[test]
    fn test_eval_cookies_only_option_cookies() {
        let content = "GET http://localhost:8000/hello\n";
        let option_cookies = [
            RequestCookie::new("fruit", "lemon"),
            RequestCookie::new("color", "green"),
        ];
        assert_eq!(
            eval_cookies(content, &option_cookies),
            vec![
                RequestCookie::new("fruit", "lemon"),
                RequestCookie::new("color", "green")
            ]
        );
    }

    #[test]
    fn test_eval_cookies_merge_option_cookies() {
        let content = "\
GET http://localhost:8000/hello
[Cookies]
fruit: lemon
";
        let option_cookies = [RequestCookie::new("color", "green")];
        assert_eq!(
            eval_cookies(content, &option_cookies),
            vec![
                RequestCookie::new("fruit", "lemon"),
                RequestCookie::new("color", "green")
            ]
        );
    }

    #[test]
    fn test_eval_cookies_hurl_file_takes_precedence() {
        let content = "\
GET http://localhost:8000/hello
[Cookies]
fruit: lemon
";
        let option_cookies = [
            RequestCookie::new("fruit", "apple"),
            RequestCookie::new("color", "green"),
        ];
        assert_eq!(
            eval_cookies(content, &option_cookies),
            vec![
                RequestCookie::new("fruit", "lemon"),
                RequestCookie::new("color", "green")
            ]
        );
    }

    #[test]
    fn test_eval_cookies_names_are_case_sensitive() {
        let content = "\
GET http://localhost:8000/hello
[Cookies]
Fruit: lemon
";
        let option_cookies = [RequestCookie::new("fruit", "apple")];
        assert_eq!(
            eval_cookies(content, &option_cookies),
            vec![
                RequestCookie::new("Fruit", "lemon"),
                RequestCookie::new("fruit", "apple")
            ]
        );
    }

    #[test]
    fn test_eval_cookies_with_template() {
        let content = "\
GET http://localhost:8000/hello
[Cookies]
{{name}}: {{value}}
";
        let request = parse_request(content);
        let headers = HeaderVec::new();
        let mut variables = VariableSet::new();
        variables.insert("name".to_string(), Value::String("fruit".to_string()));
        variables.insert("value".to_string(), Value::String("lemon".to_string()));
        let option_cookies = [RequestCookie::new("fruit", "apple")];
        let cookies = eval_request(
            &request,
            &headers,
            &option_cookies,
            &variables,
            &new_context_dir("/home", ""),
        )
        .unwrap()
        .cookies;
        assert_eq!(cookies, vec![RequestCookie::new("fruit", "lemon")]);
    }

    #[test]
    fn clear_cookie_store() {
        assert!(!get_cmd_cookie_storage_clear(&hello_request()));

        let line_terminator = LineTerminator {
            space0: whitespace(),
            comment: None,
            newline: whitespace(),
        };
        assert!(get_cmd_cookie_storage_clear(&Request {
            line_terminators: vec![LineTerminator {
                space0: whitespace(),
                comment: Some(Comment {
                    value: "@cookie_storage_clear".to_string(),
                    source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
                }),
                newline: whitespace(),
            }],
            space0: whitespace(),
            method: AstMethod::new("GET"),
            space1: whitespace(),
            url: Template::new(
                None,
                vec![TemplateElement::String {
                    value: "http:///localhost".to_string(),
                    source: "http://localhost".to_source(),
                },],
                SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0))
            ),
            line_terminator0: line_terminator,
            headers: vec![],
            sections: vec![],
            body: None,
            source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
        }));
    }

    #[test]
    fn add_cookie_in_storage() {
        assert_eq!(None, get_cmd_cookie_storage_set(&hello_request()));

        let line_terminator = LineTerminator {
            space0: whitespace(),
            comment: None,
            newline: whitespace(),
        };
        assert_eq!(
            Some("localhost\tFALSE\t/\tFALSE\t0\tcookie1\tvalueA".to_string()),
            get_cmd_cookie_storage_set(&Request {
                line_terminators: vec![LineTerminator {
                    space0: whitespace(),
                    comment: Some(Comment {
                        value:
                            "@cookie_storage_set: localhost\tFALSE\t/\tFALSE\t0\tcookie1\tvalueA"
                                .to_string(),
                        source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
                    }),
                    newline: whitespace(),
                }],
                space0: whitespace(),
                method: AstMethod::new("GET"),
                space1: whitespace(),
                url: Template::new(
                    None,
                    vec![TemplateElement::String {
                        value: "http:///localhost".to_string(),
                        source: "http://localhost".to_source(),
                    },],
                    SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0))
                ),
                line_terminator0: line_terminator,
                headers: vec![],
                sections: vec![],
                body: None,
                source_info: SourceInfo::new(Pos::new(0, 0), Pos::new(0, 0)),
            })
        );
    }
}
