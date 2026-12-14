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
mod args;
mod commands;
mod config_file;
mod context;
mod duration;
mod env_vars;
mod error;
mod secret;
mod variables;
mod variables_file;

use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::Duration;

use hurl::http;
use hurl::http::{
    CertFile, CredentialForwarding, FollowLocation, Header, HeaderVec, RequestCookie,
    RequestedHttpVersion,
};
use hurl::pretty::PrettyMode;
use hurl::runner::{Output, RunnerOptions, RunnerOptionsBuilder, Value};
use hurl::util::logger;
use hurl::util::logger::{LoggerOptions, LoggerOptionsBuilder};
use hurl::util::path::ContextDir;
use hurl_core::input::{Input, InputKind};
use hurl_core::types::{BytesPerSec, Count};

use crate::cli::CliError;
pub use context::RunContext;
pub use env_vars::EnvVars;
pub use error::CliOptionsError;

/// All the options that can be used with the Hurl command line.
///
/// Values come from the config file, environment variables and command line arguments, in
/// increasing order of priority (see [`parse`]).
///
/// Each field maps one-to-one to a command line option and holds its value with as little
/// processing as possible. By contrast, [`RunnerOptions`] holds structured, validated data. For
/// instance, `--header "name: value"` is stored as a `Vec<String>` in [`CliOptions`] and as a
/// [`HeaderVec`] in [`RunnerOptions`]. Use [`CliOptions::to_runner_options`] to convert between
/// the two.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliOptions {
    pub aws_sigv4: Option<String>,
    pub cacert_file: Option<PathBuf>,
    pub client_cert_file: Option<String>,
    pub client_key_file: Option<PathBuf>,
    pub color_stdout: BoolOpt,
    pub color_stderr: BoolOpt,
    pub compressed: bool,
    pub connect_timeout: Duration,
    pub connects_to: Vec<String>,
    pub continue_on_error: bool,
    pub cookies: Option<String>,
    pub cookie_output_file: Option<PathBuf>,
    pub curl_file: Option<PathBuf>,
    pub delay: Duration,
    pub digest: bool,
    pub error_format: ErrorFormat,
    pub fail_with_body: bool,
    pub file_root: Option<PathBuf>,
    pub follow_location: bool,
    pub follow_location_trusted: bool,
    pub from_entry: Option<usize>,
    pub headers: Vec<String>,
    pub html_dir: Option<PathBuf>,
    pub http_version: Option<HttpVersion>,
    pub no_assert: bool,
    pub no_jsonpath_coercion: bool,
    pub include: bool,
    pub input_files: Vec<Input>,
    pub insecure: bool,
    pub ip_resolve: Option<IpResolve>,
    pub jobs: Option<usize>,
    pub json_report_dir: Option<PathBuf>,
    pub junit_file: Option<PathBuf>,
    pub limit_rate: Option<BytesPerSec>,
    pub max_filesize: Option<u64>,
    pub max_redirect: Count,
    pub negotiate: bool,
    pub netrc: bool,
    pub netrc_file: Option<PathBuf>,
    pub netrc_optional: bool,
    pub no_cookie_store: bool,
    pub no_headers: Vec<String>,
    pub no_proxy: Option<String>,
    pub ntlm: bool,
    pub output: Option<Output>,
    pub output_type: OutputType,
    pub parallel: BoolOpt,
    pub path_as_is: bool,
    pub pinned_pub_key: Option<String>,
    pub pretty: PrettyMode,
    pub progress_bar: BoolOpt,
    pub proxy: Option<String>,
    pub proxy_headers: Vec<String>,
    pub repeat: Option<Count>,
    pub resolves: Vec<String>,
    pub retry: Option<Count>,
    pub retry_interval: Duration,
    pub secrets: HashMap<String, String>,
    pub ssl_no_revoke: bool,
    pub tap_file: Option<PathBuf>,
    pub test: bool,
    pub timeout: Duration,
    pub tls_max: Option<TlsVersion>,
    pub tls_min: Option<TlsVersion>,
    pub to_entry: Option<usize>,
    pub unix_socket: Option<PathBuf>,
    pub user: Option<String>,
    pub user_agent: Option<String>,
    pub variables: HashMap<String, Value>,
    pub verbosity: Option<Verbosity>,
}

/// Controls a boolean option that can either be explicitly configured or
/// determined automatically.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum BoolOpt {
    /// This option has been set explicitly (by user, or by the running context)
    Set(bool),
    /// This option has not been set yet and will be valued latter
    #[default]
    Auto,
}

impl BoolOpt {
    /// Returns the value if it has been set explicitly, panics otherwise.
    pub fn get(&self) -> bool {
        match self {
            BoolOpt::Set(val) => *val,
            BoolOpt::Auto => panic!("no value set"),
        }
    }

    /// Returns the value if it has been set explicitly, or a default one.
    pub fn unwrap_or(&self, default: bool) -> bool {
        match self {
            BoolOpt::Set(val) => *val,
            BoolOpt::Auto => default,
        }
    }
}

/// Log verbosity level.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Verbosity {
    Brief,
    Verbose,
    Debug,
}

impl FromStr for Verbosity {
    type Err = CliOptionsError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "brief" => Ok(Verbosity::Brief),
            "verbose" => Ok(Verbosity::Verbose),
            "debug" => Ok(Verbosity::Debug),
            _ => {
                let message = format!(
                    "Invalid value '{s}' for verbosity [possible values: brief, verbose, debug]"
                );
                Err(CliOptionsError::Error(message))
            }
        }
    }
}

/// Error format: short or long.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ErrorFormat {
    /// Default brief error.
    Short,
    /// Add response to the error, with debug curl command.
    Long,
}

impl FromStr for ErrorFormat {
    type Err = CliOptionsError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "long" => Ok(ErrorFormat::Long),
            "short" => Ok(ErrorFormat::Short),
            _ => {
                let message =
                    format!("Invalid value '{s}' for error-format [possible values: long, short]");
                Err(CliOptionsError::Error(message))
            }
        }
    }
}

impl From<ErrorFormat> for logger::ErrorFormat {
    fn from(value: ErrorFormat) -> Self {
        match value {
            ErrorFormat::Short => logger::ErrorFormat::Short,
            ErrorFormat::Long => logger::ErrorFormat::Long,
        }
    }
}

/// Requested HTTP version.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum HttpVersion {
    V10,
    V11,
    V2,
    V2PriorKnowledge,
    V3,
}

impl From<HttpVersion> for RequestedHttpVersion {
    fn from(value: HttpVersion) -> Self {
        match value {
            HttpVersion::V10 => RequestedHttpVersion::Http10,
            HttpVersion::V11 => RequestedHttpVersion::Http11,
            HttpVersion::V2 => RequestedHttpVersion::Http2,
            HttpVersion::V2PriorKnowledge => RequestedHttpVersion::Http2PriorKnowledge,
            HttpVersion::V3 => RequestedHttpVersion::Http3,
        }
    }
}

/// IP protocol used.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum IpResolve {
    IpV4,
    IpV6,
}

impl From<IpResolve> for http::IpResolve {
    fn from(value: IpResolve) -> Self {
        match value {
            IpResolve::IpV4 => http::IpResolve::IpV4,
            IpResolve::IpV6 => http::IpResolve::IpV6,
        }
    }
}

/// TLS version
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum TlsVersion {
    Tls10,
    Tls11,
    Tls12,
    Tls13,
}

impl From<TlsVersion> for http::TlsVersion {
    fn from(value: TlsVersion) -> Self {
        match value {
            TlsVersion::Tls10 => http::TlsVersion::Tls10,
            TlsVersion::Tls11 => http::TlsVersion::Tls11,
            TlsVersion::Tls12 => http::TlsVersion::Tls12,
            TlsVersion::Tls13 => http::TlsVersion::Tls13,
        }
    }
}

impl FromStr for TlsVersion {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "1.0" => Ok(TlsVersion::Tls10),
            "1.1" => Ok(TlsVersion::Tls11),
            "1.2" => Ok(TlsVersion::Tls12),
            "1.3" => Ok(TlsVersion::Tls13),
            _ => Err("expecting 1.0, 1.1, 1.2 or 1.3"),
        }
    }
}

fn get_version() -> String {
    let libcurl_version = http::libcurl_version_info();
    let pkg_version = env!("CARGO_PKG_VERSION");
    format!(
        "{} ({}) {}\nFeatures (libcurl):  {}\nFeatures (built-in): brotli",
        pkg_version,
        libcurl_version.host,
        libcurl_version.libraries.join(" "),
        libcurl_version.features.join(" ")
    )
}

/// Parses the Hurl CLI options and returns a [`CliOptions`] result, given list of command line arguments,
/// a run `context` and environment variables.
pub fn parse<I>(
    args: I,
    context: &RunContext,
    env_vars: &EnvVars,
) -> Result<CliOptions, CliOptionsError>
where
    I: IntoIterator<Item = OsString>,
{
    let options = CliOptions::default();
    let options = config_file::parse_config_file(context.config_file_path(), options)?;
    let options = env_vars::parse_env_vars(env_vars, options)?;
    let options = args::parse_cli_args(args, context, options)?;
    let options = resolve_implicit(context, options);
    Ok(options)
}

/// Resolves each option that has not been set by the user and that has implicit value.
fn resolve_implicit(context: &RunContext, default_options: CliOptions) -> CliOptions {
    let mut options = default_options;

    // The progress bar is automatically displayed for test mode when stderr is a TTY and not running in CI.
    if let BoolOpt::Auto = options.progress_bar {
        let interactive = context.is_stderr_term() && !context.is_ci();
        options.progress_bar = BoolOpt::Set(options.test && interactive);
    }
    // Parallel is on for test mode
    if let BoolOpt::Auto = options.parallel {
        options.parallel = BoolOpt::Set(options.test);
    }
    // No output for test mode
    if let OutputType::ResponseBody = options.output_type
        && options.test
    {
        options.output_type = OutputType::NoOutput;
    }

    // If stdout is not a terminal, disable prettifying
    if let PrettyMode::Automatic = options.pretty
        && !context.is_stdout_term()
    {
        options.pretty = PrettyMode::None;
    }
    // Color depends on standard streams being terminal or not
    if let BoolOpt::Auto = options.color_stdout {
        options.color_stdout = BoolOpt::Set(context.is_stdout_term());
    }
    if let BoolOpt::Auto = options.color_stderr {
        options.color_stderr = BoolOpt::Set(context.is_stderr_term());
    }

    options
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputType {
    /// The last HTTP response body of a Hurl file is outputted on standard output.
    ResponseBody,
    /// The whole Hurl file run is exported in a structured JSON export on standard output.
    Json,
    /// Nothing is outputted on standard output when a Hurl file run is completed.
    NoOutput,
}

impl Default for CliOptions {
    fn default() -> Self {
        CliOptions {
            aws_sigv4: None,
            cacert_file: None,
            client_cert_file: None,
            client_key_file: None,
            color_stdout: BoolOpt::Auto,
            color_stderr: BoolOpt::Auto,
            compressed: false,
            connect_timeout: Duration::from_secs(300),
            connects_to: Vec::new(),
            continue_on_error: false,
            cookies: None,
            cookie_output_file: None,
            curl_file: None,
            delay: Duration::from_millis(0),
            digest: false,
            error_format: ErrorFormat::Short,
            fail_with_body: false,
            file_root: None,
            follow_location: false,
            follow_location_trusted: false,
            from_entry: None,
            headers: Vec::new(),
            html_dir: None,
            http_version: None,
            no_assert: false,
            no_jsonpath_coercion: false,
            include: false,
            input_files: Vec::new(),
            insecure: false,
            ip_resolve: None,
            jobs: None,
            json_report_dir: None,
            junit_file: None,
            limit_rate: None,
            max_filesize: None,
            max_redirect: Count::Finite(50),
            negotiate: false,
            netrc: false,
            netrc_file: None,
            netrc_optional: false,
            no_cookie_store: false,
            no_headers: Vec::new(),
            no_proxy: None,
            ntlm: false,
            output: None,
            output_type: OutputType::ResponseBody,
            parallel: BoolOpt::Auto,
            path_as_is: false,
            pinned_pub_key: None,
            pretty: PrettyMode::Automatic,
            progress_bar: BoolOpt::Auto,
            proxy: None,
            proxy_headers: Vec::new(),
            repeat: None,
            resolves: Vec::new(),
            retry: None,
            retry_interval: Duration::from_millis(1000),
            secrets: HashMap::new(),
            ssl_no_revoke: false,
            tap_file: None,
            test: false,
            timeout: Duration::from_secs(300),
            tls_max: None,
            tls_min: None,
            to_entry: None,
            unix_socket: None,
            user: None,
            user_agent: None,
            variables: HashMap::new(),
            verbosity: None,
        }
    }
}

impl CliOptions {
    /// Converts this instance of [`CliOptions`] to an instance of [`RunnerOptions`]
    pub fn to_runner_options(
        &self,
        filename: &Input,
        current_dir: &Path,
    ) -> Result<RunnerOptions, CliError> {
        let aws_sigv4 = self.aws_sigv4.clone();
        let cacert_file = self.cacert_file.clone();
        let client_cert_file = match &self.client_cert_file {
            Some(value) => {
                // The value is in the form `certificate[:password]`, we only check the certificate part.
                let cert = CertFile::from(value.as_str());
                if !cert.path.is_file() {
                    let msg = format!("File {} is not a file", cert.path.display());
                    return Err(CliError::InvalidOption(msg));
                }
                Some(cert)
            }
            None => None,
        };
        let client_key_file = self.client_key_file.clone();
        let compressed = self.compressed;
        let connect_timeout = self.connect_timeout;
        let connects_to = self.connects_to.clone();
        let base_dir = match filename.kind() {
            InputKind::File(path) => path.parent().unwrap(),
            InputKind::Stdin(_) => current_dir,
        };
        // `file_root` is being deprecated in favor of `base_dir` and allow read/write access.
        let file_root = match &self.file_root {
            Some(f) => Path::new(f),
            None => match filename.kind() {
                InputKind::File(path) => path.parent().unwrap(),
                InputKind::Stdin(_) => current_dir,
            },
        };
        let color_stdout = self.color_stdout;
        let context_dir = ContextDir::new(base_dir, current_dir, file_root);
        let continue_on_error = self.continue_on_error;

        // --cookie can be either data or input file.
        let (cookie_input_file, cookies) = parse_cookie_arg(self.cookies.as_deref());
        let delay = self.delay;
        let digest = self.digest;
        let fail_with_body = self.fail_with_body;
        let follow_location = self.follow_location;
        let follow_location_trusted = self.follow_location_trusted;
        let follow_location = match (follow_location, follow_location_trusted) {
            (true, true) => FollowLocation::Follow(CredentialForwarding::AllHosts),
            (true, false) => FollowLocation::Follow(CredentialForwarding::OnlyInitialHost),
            (false, _) => FollowLocation::No,
        };
        let from_entry = self.from_entry;

        // TODO: do we want to manage the headers with no content? There are two type of no-content
        // headers: `foo:` and `foo;`. The first one can be used to remove libcurl headers (`Host:`)
        // while the second one is used to send an empty header.
        // See <https://github.com/Orange-OpenSource/hurl/issues/3536>
        let mut headers = HeaderVec::new();
        for header in self.headers.iter() {
            match Header::parse(header) {
                Some(header) => headers.push(header),
                None => {
                    let msg = format!("Invalid header <{header}>, missing `:`");
                    return Err(CliError::InvalidOption(msg));
                }
            }
        }

        let http_version = match self.http_version {
            Some(version) => version.into(),
            None => RequestedHttpVersion::default(),
        };
        let insecure = self.insecure;
        let ip_resolve = match self.ip_resolve {
            Some(ip) => ip.into(),
            None => http::IpResolve::default(),
        };
        let max_filesize = self.max_filesize;
        // Like curl, we don't differentiate upload and download limit rate, we have
        // only one option.
        let max_recv_speed = self.limit_rate;
        let max_send_speed = self.limit_rate;
        let max_redirect = self.max_redirect;
        let netrc = self.netrc;
        let netrc_file = self.netrc_file.clone();
        let netrc_optional = self.netrc_optional;
        let no_assert = self.no_assert;
        let use_jsonpath_coercion = !self.no_jsonpath_coercion;
        let mut no_headers = Vec::new();
        for no_header in self.no_headers.iter() {
            let no_header = no_header.trim().to_string();
            if no_header.is_empty() {
                return Err(CliError::InvalidOption("Missing header name".to_string()));
            }
            no_headers.push(no_header);
        }
        let no_headers = self.no_headers.clone();
        let no_proxy = self.no_proxy.clone();
        let output = self.output.clone();
        let path_as_is = self.path_as_is;
        let pinned_pub_key = self.pinned_pub_key.clone();
        let pretty = self.pretty;
        let proxy = self.proxy.clone();
        let mut proxy_headers = HeaderVec::new();
        for proxy_header in self.proxy_headers.iter() {
            match Header::parse(proxy_header) {
                Some(header) => proxy_headers.push(header),
                None => {
                    let msg = format!("Invalid proxy header <{proxy_header}>, missing `:`");
                    return Err(CliError::InvalidOption(msg));
                }
            }
        }
        let resolves = self.resolves.clone();
        let retry = self.retry;
        let retry_interval = self.retry_interval;
        let ssl_no_revoke = self.ssl_no_revoke;
        let negotiate = self.negotiate;
        let ntlm = self.ntlm;
        let timeout = self.timeout;
        let tls_max = match self.tls_max {
            Some(version) => version.into(),
            None => http::TlsVersion::default(),
        };
        let tls_min = match self.tls_min {
            Some(version) => version.into(),
            None => http::TlsVersion::default(),
        };
        let to_entry = self.to_entry;
        let unix_socket = self.unix_socket.clone();
        let use_cookie_store = !self.no_cookie_store;
        let user = self.user.clone();
        let user_agent = self.user_agent.clone();

        Ok(RunnerOptionsBuilder::new()
            .aws_sigv4(aws_sigv4)
            .cacert_file(cacert_file)
            .client_cert_file(client_cert_file)
            .client_key_file(client_key_file)
            .delay(delay)
            .digest(digest)
            .color_stdout(color_stdout.get())
            .compressed(compressed)
            .connect_timeout(connect_timeout)
            .connects_to(&connects_to)
            .continue_on_error(continue_on_error)
            .context_dir(&context_dir)
            .cookies(&cookies)
            .cookie_input_file(cookie_input_file)
            .fail_with_body(fail_with_body)
            .follow_location(follow_location)
            .from_entry(from_entry)
            .headers(headers)
            .http_version(http_version)
            .insecure(insecure)
            .ip_resolve(ip_resolve)
            .max_filesize(max_filesize)
            .max_recv_speed(max_recv_speed)
            .max_redirect(max_redirect)
            .max_send_speed(max_send_speed)
            .negotiate(negotiate)
            .netrc(netrc)
            .netrc_file(netrc_file)
            .netrc_optional(netrc_optional)
            .no_assert(no_assert)
            .use_jsonpath_coercion(use_jsonpath_coercion)
            .no_proxy(no_proxy)
            .no_headers(no_headers)
            .ntlm(ntlm)
            .output(output)
            .path_as_is(path_as_is)
            .pinned_pub_key(pinned_pub_key)
            .pretty(pretty)
            .proxy(proxy)
            .proxy_headers(proxy_headers)
            .resolves(&resolves)
            .retry(retry)
            .retry_interval(retry_interval)
            .ssl_no_revoke(ssl_no_revoke)
            .timeout(timeout)
            .tls_max(tls_max)
            .tls_min(tls_min)
            .to_entry(to_entry)
            .unix_socket(unix_socket)
            .use_cookie_store(use_cookie_store)
            .user(user)
            .user_agent(user_agent)
            .build())
    }

    /// Converts this instance of [`CliOptions`] to an instance of [`LoggerOptions`]
    pub fn to_logger_options(&self) -> LoggerOptions {
        let verbosity = self.verbosity.map(|v| match v {
            Verbosity::Brief => logger::Verbosity::LowVerbose,
            Verbosity::Verbose => logger::Verbosity::Verbose,
            Verbosity::Debug => logger::Verbosity::VeryVerbose,
        });
        LoggerOptionsBuilder::new()
            .color(self.color_stderr.get())
            .error_format(self.error_format.into())
            .verbosity(verbosity)
            .build()
    }
}

/// Parses the `--cookie` argument `arg`, and returns either a cookie input file or a list of cookies.
///
/// Like curl, if `arg` contains a `=`, it is parsed as cookies data (with format
/// `NAME1=VALUE1; NAME2=VALUE2`), otherwise it's a path to a cookie file (using the Netscape cookie
/// file format).
fn parse_cookie_arg(arg: Option<&str>) -> (Option<PathBuf>, Vec<RequestCookie>) {
    match arg {
        Some(data) if data.contains('=') => (None, RequestCookie::from_header(data)),
        Some(filename) => (Some(PathBuf::from(filename)), vec![]),
        None => (None, vec![]),
    }
}

#[cfg(test)]
mod tests {
    use crate::cli::options::{EnvVars, HttpVersion, RunContext, TlsVersion};
    use crate::cli::{OutputType, options};
    use hurl::http::RequestCookie;
    use hurl::pretty::PrettyMode;
    use std::collections::HashMap;
    use std::ffi::OsString;
    use std::path::PathBuf;
    use std::{env, fs};

    fn args_from(args: &[&str]) -> Vec<OsString> {
        args.iter().map(OsString::from).collect::<Vec<_>>()
    }

    /// Creates an empty Hurl file named `name` in the temp dir and returns its path as string.
    fn tmp_hurl_file(name: &str) -> String {
        let path = env::temp_dir().join(name);
        if !path.exists() {
            fs::write(&path, "GET http://localhost\n").unwrap();
        }
        path.to_string_lossy().to_string()
    }

    /// Create a temporary home and a Hurl config file with content under this home and returns
    /// the home path.
    fn tmp_hurl_config(name: &str, content: &str) -> String {
        let home = env::temp_dir().join(name);
        let config_dir = home.join(".config").join("hurl");
        let config_file = config_dir.join("config");
        fs::create_dir_all(&config_dir).unwrap();
        fs::write(&config_file, content).unwrap();
        home.to_string_lossy().to_string()
    }

    #[test]
    fn parse_cookie_arg_as_file() {
        assert_eq!(options::parse_cookie_arg(None), (None, vec![]));
        assert_eq!(
            options::parse_cookie_arg(Some("cookies.txt")),
            (Some(PathBuf::from("cookies.txt")), vec![])
        );
        assert_eq!(
            options::parse_cookie_arg(Some("/tmp/my cookies;v2.txt")),
            (Some(PathBuf::from("/tmp/my cookies;v2.txt")), vec![])
        );
    }

    #[test]
    fn parse_cookie_arg_as_data() {
        assert_eq!(
            options::parse_cookie_arg(Some("fruit=lemon")),
            (None, vec![RequestCookie::new("fruit", "lemon")])
        );
        assert_eq!(
            options::parse_cookie_arg(Some("fruit=lemon; color=green")),
            (
                None,
                vec![
                    RequestCookie::new("fruit", "lemon"),
                    RequestCookie::new("color", "green")
                ]
            )
        );
        assert_eq!(
            options::parse_cookie_arg(Some("fruit=")),
            (None, vec![RequestCookie::new("fruit", "")])
        );
        // Like curl, any argument with a `=` is data, even if it looks like a path.
        assert_eq!(
            options::parse_cookie_arg(Some("/tmp/a=b.txt")),
            (None, vec![RequestCookie::new("/tmp/a", "b.txt")])
        );
    }

    #[test]
    fn location_trusted_arg_overrides_location_env_var() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let env_vars = HashMap::from([("HURL_LOCATION".to_string(), "false".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let file = tmp_hurl_file("foo.hurl");
        let args = ["hurl", "--location-trusted", &file];

        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(opts.follow_location);
        assert!(opts.follow_location_trusted);
    }

    #[test]
    fn test_interactive_default() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");
        let env_vars = HashMap::new();
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(!opts.test);
        assert!(!opts.progress_bar.get());
        assert!(!opts.parallel.get());
        assert_eq!(opts.output_type, OutputType::ResponseBody);
        assert!(opts.color_stdout.get());
        assert!(opts.color_stderr.get());
        assert_eq!(opts.pretty, PrettyMode::Automatic);
    }

    #[test]
    fn test_no_interactive_default() {
        let stdin_term = false;
        let stdout_term = false;
        let stderr_term = false;
        let file = tmp_hurl_file("foo.hurl");
        let env_vars = HashMap::new();
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(!opts.test);
        assert!(!opts.progress_bar.get());
        assert!(!opts.parallel.get());
        assert_eq!(opts.output_type, OutputType::ResponseBody);
        assert!(!opts.color_stdout.get());
        assert!(!opts.color_stderr.get());
        assert_eq!(opts.pretty, PrettyMode::None);
    }

    #[test]
    fn test_env_var_imply_progress_parallel_no_output() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");

        // Test with HURL_TEST true
        let env_vars = HashMap::from([("HURL_TEST".to_string(), "true".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(opts.test);
        assert!(opts.progress_bar.get());
        assert!(opts.parallel.get());
        assert_eq!(opts.output_type, OutputType::NoOutput);
    }

    #[test]
    fn ci_context_imply_no_interactive() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");

        // Test with CI env var
        let env_vars = HashMap::from([("CI".to_string(), "1".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", "--test", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(opts.test);
        assert!(!opts.progress_bar.get());
        assert!(opts.parallel.get());
        assert_eq!(opts.output_type, OutputType::NoOutput);
    }

    #[test]
    fn respect_no_color_env_var() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");

        let env_vars = HashMap::from([("NO_COLOR".to_string(), "1".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(!opts.color_stdout.get());
        assert!(!opts.color_stderr.get());
    }

    #[test]
    fn cli_args_higher_priority_on_http_version() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let env_vars = HashMap::from([("HURL_HTTP3".to_string(), "1".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let file = tmp_hurl_file("foo.hurl");
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let args = ["hurl", &file];
        let args = args_from(&args);
        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert_eq!(opts.http_version, Some(HttpVersion::V3));

        let args = ["hurl", "--http2", &file];
        let args = args_from(&args);
        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert_eq!(opts.http_version, Some(HttpVersion::V2));
    }

    #[test]
    fn test_config_file_imply_progress_parallel_no_output() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");

        // Test with --test in config file
        let home = tmp_hurl_config("home_for_a", "--test");

        let env_vars = HashMap::from([("HOME".to_string(), home)]);
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(opts.test);
        assert!(opts.progress_bar.get());
        assert!(opts.parallel.get());
        assert_eq!(opts.output_type, OutputType::NoOutput);
    }

    #[test]
    fn priority_order_is_from_config_to_env_vars_to_cli_args() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;

        // Default value in interactive env
        let env_vars = HashMap::new();
        let env_vars = EnvVars::new(env_vars);
        let file = tmp_hurl_file("foo.hurl");
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(opts.color_stdout.get());
        assert!(opts.color_stderr.get());

        // Add --no-color in config file
        let home = tmp_hurl_config("home_for_b", "--no-color");
        let env_vars = HashMap::from([("HOME".to_string(), home)]);
        let env_vars = EnvVars::new(env_vars);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(!opts.color_stdout.get());
        assert!(!opts.color_stderr.get());

        // Add HURL_COLOR=1 in env vars
        let home = tmp_hurl_config("home_for_b", "--no-color");
        let env_vars = HashMap::from([
            ("HOME".to_string(), home),
            ("HURL_COLOR".to_string(), "1".to_string()),
        ]);
        let env_vars = EnvVars::new(env_vars);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(opts.color_stdout.get());
        assert!(opts.color_stderr.get());

        // Finally, test with --no-color in cli
        let home = tmp_hurl_config("home_for_b", "--no-color");
        let env_vars = HashMap::from([
            ("HOME".to_string(), home),
            ("HURL_COLOR".to_string(), "1".to_string()),
        ]);
        let env_vars = EnvVars::new(env_vars);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);
        let args = ["hurl", "--no-color", &file];
        let args = args_from(&args);
        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert!(!opts.color_stdout.get());
        assert!(!opts.color_stderr.get());
    }

    #[test]
    fn respect_tls_max_env_var() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");

        let env_vars = HashMap::from([("HURL_TLS_MAX".to_string(), "1.2".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert_eq!(opts.tls_max, Some(TlsVersion::Tls12));
    }

    #[test]
    fn respect_tls_min_env_var() {
        let stdin_term = true;
        let stdout_term = true;
        let stderr_term = true;
        let file = tmp_hurl_file("foo.hurl");

        let env_vars = HashMap::from([("HURL_TLS_MIN".to_string(), "1.2".to_string())]);
        let env_vars = EnvVars::new(env_vars);
        let args = ["hurl", &file];
        let args = args_from(&args);
        let ctx = RunContext::new(&env_vars, stdin_term, stdout_term, stderr_term);

        let opts = options::parse(args, &ctx, &env_vars).unwrap();
        assert_eq!(opts.tls_min, Some(TlsVersion::Tls12));
    }
}
