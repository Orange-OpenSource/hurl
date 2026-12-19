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
//! Access controlled path.

use std::path::{Component, Path, PathBuf};

/// Represents the contextual directories used to run a Hurl file.
///
/// Paths given to [`ContextDir::new`] can be relative to the current directory; all stored paths
/// are absolute.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextDir {
    /// Absolute current working directory, used to make relative paths absolute (without relying
    /// on the process current directory) and to display paths.
    current_dir: PathBuf,
    /// Absolute base directory used to resolve relative file paths referenced inside a Hurl file
    /// (e.g. `file,data.bin;`). Usually, it's initialized with the parent directory of the executed
    /// Hurl file or the current directory if input file is stdin.
    base_dir: PathBuf,
    /// Paths whose descendants can be read.
    allowed_read_paths: AllowedPathVec,
    /// Paths whose descendants can be written.
    allowed_write_paths: AllowedPathVec,
}

impl ContextDir {
    /// Returns a context directory.
    ///
    /// `current_dir` must be an absolute path. `base_dir` and allowed paths can be relative, in
    /// this case they're relative to `current_dir`. `base_dir` is always allowed for read and write.
    pub fn new(
        current_dir: &Path,
        base_dir: &Path,
        allowed_read_paths: &[&Path],
        allowed_write_paths: &[&Path],
    ) -> ContextDir {
        let base_dir = current_dir.join(base_dir);
        let allowed_read_paths = AllowedPathVec::new(current_dir, &base_dir, allowed_read_paths);
        let allowed_write_paths = AllowedPathVec::new(current_dir, &base_dir, allowed_write_paths);

        ContextDir {
            current_dir: current_dir.to_path_buf(),
            base_dir,
            allowed_read_paths,
            allowed_write_paths,
        }
    }

    /// Returns the absolute path of `filename`, used for I/O and access checks.
    ///
    /// If `filename` is absolute, it's returned as is. If `filename` is relative, it's returned
    /// adjoined to `base_dir`.
    pub fn resolved_path(&self, filename: &Path) -> PathBuf {
        self.base_dir.join(filename)
    }

    /// Returns the path of `filename` to display to users (curl command, logs...).
    ///
    /// If `filename` is absolute, it's returned as is. If `filename` is relative, it's resolved and
    /// returned relative to the current directory when possible, absolute otherwise.
    pub fn display_path(&self, filename: &Path) -> PathBuf {
        if filename.is_absolute() {
            return filename.to_path_buf();
        }
        // Only the base directory is made relative to the current directory: `filename` is
        // appended as written, so its components are not normalized (for instance, `./-` must not
        // become `-`, which curl interprets as standard input/output).
        let base_dir = self
            .base_dir
            .strip_prefix(&self.current_dir)
            .unwrap_or(&self.base_dir);
        base_dir.join(filename)
    }

    /// Checks if a given `path` read access is authorized.
    pub fn is_read_allowed(&self, path: &Path) -> bool {
        self.allowed_read_paths
            .is_allowed(&self.resolved_path(path))
    }

    /// Checks if a given `path` write access is authorized.
    pub fn is_write_allowed(&self, path: &Path) -> bool {
        self.allowed_write_paths
            .is_allowed(&self.resolved_path(path))
    }
}

/// Represents a list of allowed paths. Descendants of these paths are allowed for the operation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AllowedPathVec {
    /// Absolute and resolved allowed paths.
    paths: Vec<PathBuf>,
}

impl AllowedPathVec {
    /// Creates an instance of [`AllowedPathVec`].
    ///
    /// Relative `paths` are relative to `current_dir`. `base_dir` is always allowed. Both
    /// `current_dir` and `base_dir` must be absolute.
    fn new(current_dir: &Path, base_dir: &Path, paths: &[&Path]) -> Self {
        let mut paths = paths
            .iter()
            .map(|p| absolute_path(&current_dir.join(p)))
            .collect::<Vec<_>>();
        paths.push(absolute_path(base_dir));
        AllowedPathVec { paths }
    }

    /// Returns `true` if `path` is allowed. `path` must be absolute.
    fn is_allowed(&self, path: &Path) -> bool {
        let path = absolute_path(path);
        self.paths
            .iter()
            .any(|allowed_path| path.starts_with(allowed_path))
    }
}

/// Returns the absolute form of this `path`, with symlinks resolved.
///
/// Contrary to the method [`std::fs::canonicalize`] on [`Path`], this function doesn't require
/// `path` to exist: the longest prefix of `path` that exists is canonicalized, then the remaining
/// components are appended to it, lexically normalized (they can't be resolved as they don't exist
/// on the filesystem). This is needed to check files that are not created yet, like `output` files.
fn absolute_path(path: &Path) -> PathBuf {
    let components = path.components().collect::<Vec<_>>();
    for i in (0..=components.len()).rev() {
        let prefix = components[..i].iter().collect::<PathBuf>();
        let Ok(mut resolved) = prefix.canonicalize() else {
            continue;
        };
        for component in &components[i..] {
            match component {
                Component::CurDir => {}
                Component::ParentDir => {
                    resolved.pop();
                }
                _ => resolved.push(component),
            }
        }
        return resolved;
    }
    normalize_path(path)
}

/// Returns the absolute form of this `path` with all intermediate components normalized.
/// Contrary to the methods [`std::fs::canonicalize`] on [`Path`], this function doesn't require
/// the final `path` to exist.
///
/// Borrowed from https://github.com/rust-lang/cargo/blob/master/crates/cargo-util/src/paths.rs
fn normalize_path(path: &Path) -> PathBuf {
    let mut components = path.components().peekable();
    let mut ret = if let Some(c @ Component::Prefix(..)) = components.peek().cloned() {
        components.next();
        PathBuf::from(c.as_os_str())
    } else {
        PathBuf::new()
    };

    for component in components {
        match component {
            Component::Prefix(..) => unreachable!(),
            Component::RootDir => {
                ret.push(component.as_os_str());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                ret.pop();
            }
            Component::Normal(c) => {
                ret.push(c);
            }
        }
    }
    ret
}

/// Create parent directories, if missing, given a filepath ending with a file name
pub fn create_dir_all(filename: &Path) -> Result<(), std::io::Error> {
    if let Some(parent) = filename.parent() {
        return std::fs::create_dir_all(parent);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn new_context_dir(current_dir: &str, base_dir: &str, read_paths: &[&str]) -> ContextDir {
        let read_paths = read_paths.iter().map(Path::new).collect::<Vec<_>>();
        ContextDir::new(
            Path::new(current_dir),
            Path::new(base_dir),
            &read_paths,
            &[],
        )
    }

    fn new_allowed_paths(current_dir: &str, base_dir: &str, paths: &[&str]) -> AllowedPathVec {
        let paths = paths.iter().map(Path::new).collect::<Vec<_>>();
        AllowedPathVec::new(Path::new(current_dir), Path::new(base_dir), &paths)
    }

    // Tests on `AllowedPathVec`: matching only, with absolute paths.

    #[test]
    fn allowed_paths_base_dir_is_always_allowed() {
        let paths = new_allowed_paths("/dir", "/dir/a", &[]);
        assert!(paths.is_allowed(Path::new("/dir/a")));
        assert!(paths.is_allowed(Path::new("/dir/a/foo.bin")));
        assert!(paths.is_allowed(Path::new("/dir/a/b/c/foo.bin")));

        assert!(!paths.is_allowed(Path::new("/dir")));
        assert!(!paths.is_allowed(Path::new("/dir/foo.bin")));
        assert!(!paths.is_allowed(Path::new("/other/foo.bin")));
    }

    #[test]
    fn allowed_paths_match_whole_components() {
        let paths = new_allowed_paths("/dir", "/dir", &[]);
        assert!(!paths.is_allowed(Path::new("/dirx")));
        assert!(!paths.is_allowed(Path::new("/dirx/foo.bin")));
        assert!(!paths.is_allowed(Path::new("/di")));
    }

    #[test]
    fn allowed_paths_are_normalized() {
        let paths = new_allowed_paths("/dir", "/dir", &[]);
        assert!(paths.is_allowed(Path::new("/dir/a/../foo.bin")));
        assert!(paths.is_allowed(Path::new("/dir/./foo.bin")));
        assert!(paths.is_allowed(Path::new("/other/../dir/foo.bin")));

        assert!(!paths.is_allowed(Path::new("/dir/../foo.bin")));
        assert!(!paths.is_allowed(Path::new("/dir/a/../../foo.bin")));
    }

    #[test]
    fn allowed_paths_with_multiple_paths() {
        let paths = new_allowed_paths("/dir", "/dir", &["/read1", "/read2/a"]);
        assert!(paths.is_allowed(Path::new("/dir/foo.bin")));
        assert!(paths.is_allowed(Path::new("/read1/foo.bin")));
        assert!(paths.is_allowed(Path::new("/read2/a/foo.bin")));

        assert!(!paths.is_allowed(Path::new("/read2/foo.bin")));
        assert!(!paths.is_allowed(Path::new("/other/foo.bin")));
    }

    #[test]
    fn allowed_paths_relative_paths_are_relative_to_current_dir() {
        // ```
        // $ cd /dir
        // $ hurl --allow-read ../file --allow-read data a/test.hurl
        // ```
        let paths = new_allowed_paths("/dir", "/dir/a", &["../file", "data"]);
        assert!(paths.is_allowed(Path::new("/file/foo.bin")));
        assert!(paths.is_allowed(Path::new("/dir/data/foo.bin")));

        // Not relative to base dir.
        assert!(!paths.is_allowed(Path::new("/dir/file/foo.bin")));
        assert!(!paths.is_allowed(Path::new("/dir/a/data/../../foo.bin")));
    }

    #[test]
    fn allowed_paths_root_allows_everything() {
        let paths = new_allowed_paths("/dir", "/dir", &["/"]);
        assert!(paths.is_allowed(Path::new("/")));
        assert!(paths.is_allowed(Path::new("/foo.bin")));
        assert!(paths.is_allowed(Path::new("/other/a/b/foo.bin")));
    }

    // Tests on `ContextDir`: path resolution, then access check.

    #[test]
    fn context_dir_resolved_path() {
        // ```
        // $ cd /dir
        // $ hurl a/b/test.hurl
        // ```
        let ctx = new_context_dir("/dir", "a/b", &[]);
        assert_eq!(
            ctx.resolved_path(Path::new("foo.bin")),
            Path::new("/dir/a/b/foo.bin")
        );
        assert_eq!(
            ctx.resolved_path(Path::new("../foo.bin")),
            Path::new("/dir/a/b/../foo.bin")
        );
        assert_eq!(
            ctx.resolved_path(Path::new("/other/foo.bin")),
            Path::new("/other/foo.bin")
        );

        // An absolute base dir is kept as is.
        let ctx = new_context_dir("/dir", "/other", &[]);
        assert_eq!(
            ctx.resolved_path(Path::new("foo.bin")),
            Path::new("/other/foo.bin")
        );
    }

    #[test]
    fn context_dir_display_path() {
        // ```
        // $ cd /dir
        // $ hurl a/b/test.hurl
        // ```
        let ctx = new_context_dir("/dir", "a/b", &[]);
        assert_eq!(
            ctx.display_path(Path::new("foo.bin")),
            Path::new("a/b/foo.bin")
        );
        // Filename is kept as written.
        assert_eq!(
            ctx.display_path(Path::new("./-")).to_string_lossy(),
            "a/b/./-"
        );

        // Absolute paths are displayed as is.
        assert_eq!(
            ctx.display_path(Path::new("/other/foo.bin")),
            Path::new("/other/foo.bin")
        );

        // ```
        // $ cd /dir
        // $ hurl test.hurl
        // ```
        let ctx = new_context_dir("/dir", "", &[]);
        assert_eq!(ctx.display_path(Path::new("./-")).to_string_lossy(), "./-");
        assert_eq!(
            ctx.display_path(Path::new("foo.bin")).to_string_lossy(),
            "foo.bin"
        );

        // ```
        // $ cd /dir
        // $ hurl /other/test.hurl
        // ```
        // Relative paths outside the current directory are displayed absolute.
        let ctx = new_context_dir("/dir", "/other", &[]);
        assert_eq!(
            ctx.display_path(Path::new("foo.bin")),
            Path::new("/other/foo.bin")
        );
    }

    #[test]
    fn context_dir_checks_resolved_path() {
        // ```
        // $ cd /dir
        // $ hurl --allow-read /file a/test.hurl
        // ```
        let ctx = new_context_dir("/dir", "a", &["/file"]);
        assert!(ctx.is_read_allowed(Path::new("foo.bin")));
        assert!(ctx.is_read_allowed(Path::new("b/../foo.bin")));
        assert!(ctx.is_read_allowed(Path::new("../../file/foo.bin")));
        assert!(ctx.is_read_allowed(Path::new("/file/foo.bin")));

        assert!(!ctx.is_read_allowed(Path::new("../foo.bin")));
        assert!(!ctx.is_read_allowed(Path::new("b/../../foo.bin")));
        assert!(!ctx.is_read_allowed(Path::new("/other/foo.bin")));
    }

    #[test]
    fn context_dir_read_write_are_independent() {
        let ctx = ContextDir::new(
            Path::new("/dir"),
            Path::new(""),
            &[Path::new("/read")],
            &[Path::new("/write")],
        );
        assert!(ctx.is_read_allowed(Path::new("foo.bin")));
        assert!(ctx.is_write_allowed(Path::new("foo.bin")));
        assert!(ctx.is_read_allowed(Path::new("/read/foo.bin")));
        assert!(!ctx.is_write_allowed(Path::new("/read/foo.bin")));
        assert!(!ctx.is_read_allowed(Path::new("/write/foo.bin")));
        assert!(ctx.is_write_allowed(Path::new("/write/foo.bin")));
    }

    // Tests on `absolute_path` (without symlinks, which are covered by integration tests).

    #[test]
    fn absolute_path_of_non_existing_path_is_normalized() {
        assert_eq!(
            absolute_path(Path::new("/hurl-not-found/a/b")),
            Path::new("/hurl-not-found/a/b")
        );
        assert_eq!(
            absolute_path(Path::new("/hurl-not-found/a/../b/./c")),
            Path::new("/hurl-not-found/b/c")
        );
        assert_eq!(
            absolute_path(Path::new("/hurl-not-found/../../../a")),
            Path::new("/a")
        );
    }
}
