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
    /// Current working directory, used to make relative paths absolute (without relying on the
    /// process current directory) and to display paths.
    current_dir: AbsolutePath,
    /// Base directory used to resolve relative file paths referenced inside a Hurl file
    /// (e.g. `file,data.bin;`). Usually, it's initialized with the parent directory of the executed
    /// Hurl file or the current directory if input file is stdin.
    base_dir: AbsolutePath,
    /// Paths whose descendants can be read.
    allowed_read_paths: AllowedPathVec,
    /// Paths whose descendants can be written.
    allowed_write_paths: AllowedPathVec,
}

impl ContextDir {
    /// Returns a context directory.
    ///
    /// `current_dir` must be an absolute path. `base_dir` and allowed paths can be relative. When
    /// they're relative, they're relative to `current_dir`. `base_dir` is always allowed for read and write.
    pub fn new(
        current_dir: &Path,
        base_dir: &Path,
        allowed_read_paths: &[&Path],
        allowed_write_paths: &[&Path],
    ) -> ContextDir {
        let current_dir = AbsolutePath(current_dir.to_path_buf());
        let base_dir = current_dir.join(base_dir);
        let allowed_read_paths = AllowedPathVec::new(&current_dir, &base_dir, allowed_read_paths);
        let allowed_write_paths = AllowedPathVec::new(&current_dir, &base_dir, allowed_write_paths);

        ContextDir {
            current_dir,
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
        self.base_dir.join(filename).0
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
        // appended as written, so its components are not normalized.
        let base_dir = self
            .base_dir
            .as_path()
            .strip_prefix(self.current_dir.as_path())
            .unwrap_or(self.base_dir.as_path());
        // As this method is mainly use for curl command conversion and curl interprets '-' as standard
        // input, we patch a potential file `-` to be displayed as `./-`.
        let path = base_dir.join(filename);
        if path.as_os_str() == "-" {
            Path::new(".").join(path)
        } else {
            path
        }
    }

    /// Checks if a given `path` read access is authorized.
    pub fn is_read_allowed(&self, path: &Path) -> bool {
        let absolute_path = self.base_dir.join(path);
        self.allowed_read_paths.is_allowed(&absolute_path)
    }

    /// Checks if a given `path` write access is authorized.
    pub fn is_write_allowed(&self, path: &Path) -> bool {
        let absolute_path = self.base_dir.join(path);
        self.allowed_write_paths.is_allowed(&absolute_path)
    }
}

/// Represents a list of allowed paths. Descendants of these paths are allowed for the operation.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AllowedPathVec {
    /// Resolved allowed paths.
    paths: Vec<AbsolutePath>,
}

impl AllowedPathVec {
    /// Creates an instance of [`AllowedPathVec`].
    ///
    /// Relative `paths` are relative to `current_dir`. `base_dir` is always allowed.
    fn new(current_dir: &AbsolutePath, base_dir: &AbsolutePath, paths: &[&Path]) -> Self {
        let mut paths = paths
            .iter()
            .map(|p| current_dir.join(p).resolve())
            .collect::<Vec<_>>();
        paths.push(base_dir.resolve());
        AllowedPathVec { paths }
    }

    /// Returns `true` if `path` is allowed.
    fn is_allowed(&self, path: &AbsolutePath) -> bool {
        let path = path.resolve();
        self.paths
            .iter()
            .any(|allowed_path| path.as_path().starts_with(allowed_path.as_path()))
    }
}

/// An absolute path.
///
/// The only way to build an absolute path from a relative one is to join it to an existing
/// [`AbsolutePath`], so a relative path can't be used where an absolute one is expected.
#[derive(Clone, Debug, PartialEq, Eq)]
struct AbsolutePath(PathBuf);

impl AbsolutePath {
    /// Returns a new absolute path, adjoining `path` to this path. If `path` is absolute, it
    /// replaces this path.
    fn join(&self, path: &Path) -> AbsolutePath {
        AbsolutePath(self.0.join(path))
    }

    /// Returns this absolute path, with symlinks and `.`/`..` components resolved
    /// (see [`absolute_path`]).
    fn resolve(&self) -> AbsolutePath {
        AbsolutePath(absolute_path(&self.0))
    }

    fn as_path(&self) -> &Path {
        &self.0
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
        let current_dir = AbsolutePath(PathBuf::from(current_dir));
        let base_dir = current_dir.join(Path::new(base_dir));
        let paths = paths.iter().map(Path::new).collect::<Vec<_>>();
        AllowedPathVec::new(&current_dir, &base_dir, &paths)
    }

    fn is_allowed(paths: &AllowedPathVec, path: &str) -> bool {
        paths.is_allowed(&AbsolutePath(PathBuf::from(path)))
    }

    // Tests on `AllowedPathVec`: matching only, with absolute paths.

    #[test]
    fn allowed_paths_base_dir_is_always_allowed() {
        let paths = new_allowed_paths("/dir", "/dir/a", &[]);
        assert!(is_allowed(&paths, "/dir/a"));
        assert!(is_allowed(&paths, "/dir/a/foo.bin"));
        assert!(is_allowed(&paths, "/dir/a/b/c/foo.bin"));

        assert!(!is_allowed(&paths, "/dir"));
        assert!(!is_allowed(&paths, "/dir/foo.bin"));
        assert!(!is_allowed(&paths, "/other/foo.bin"));
    }

    #[test]
    fn allowed_paths_match_whole_components() {
        let paths = new_allowed_paths("/dir", "/dir", &[]);
        assert!(!is_allowed(&paths, "/dirx"));
        assert!(!is_allowed(&paths, "/dirx/foo.bin"));
        assert!(!is_allowed(&paths, "/di"));
    }

    #[test]
    fn allowed_paths_are_normalized() {
        let paths = new_allowed_paths("/dir", "/dir", &[]);
        assert!(is_allowed(&paths, "/dir/a/../foo.bin"));
        assert!(is_allowed(&paths, "/dir/./foo.bin"));
        assert!(is_allowed(&paths, "/other/../dir/foo.bin"));

        assert!(!is_allowed(&paths, "/dir/../foo.bin"));
        assert!(!is_allowed(&paths, "/dir/a/../../foo.bin"));
    }

    #[test]
    fn allowed_paths_with_multiple_paths() {
        let paths = new_allowed_paths("/dir", "/dir", &["/read1", "/read2/a"]);
        assert!(is_allowed(&paths, "/dir/foo.bin"));
        assert!(is_allowed(&paths, "/read1/foo.bin"));
        assert!(is_allowed(&paths, "/read2/a/foo.bin"));

        assert!(!is_allowed(&paths, "/read2/foo.bin"));
        assert!(!is_allowed(&paths, "/other/foo.bin"));
    }

    #[test]
    fn allowed_paths_relative_paths_are_relative_to_current_dir() {
        // ```
        // $ cd /dir
        // $ hurl --allow-read ../file --allow-read data a/test.hurl
        // ```
        let paths = new_allowed_paths("/dir", "/dir/a", &["../file", "data"]);
        assert!(is_allowed(&paths, "/file/foo.bin"));
        assert!(is_allowed(&paths, "/dir/data/foo.bin"));

        // Not relative to base dir.
        assert!(!is_allowed(&paths, "/dir/file/foo.bin"));
        assert!(!is_allowed(&paths, "/dir/a/data/../../foo.bin"));
    }

    #[test]
    fn allowed_paths_root_allows_everything() {
        let paths = new_allowed_paths("/dir", "/dir", &["/"]);
        assert!(is_allowed(&paths, "/"));
        assert!(is_allowed(&paths, "/foo.bin"));
        assert!(is_allowed(&paths, "/other/a/b/foo.bin"));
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
    #[cfg(unix)]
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

    #[test]
    #[cfg(windows)]
    fn absolute_path_of_non_existing_path_is_normalized() {
        // The existing prefix `C:\` is canonicalized by `std::fs::canonicalize`, which returns
        // the verbatim form `\\?\C:\`.
        assert_eq!(
            absolute_path(Path::new(r"C:\hurl-not-found\a\b")),
            Path::new(r"\\?\C:\hurl-not-found\a\b")
        );
        assert_eq!(
            absolute_path(Path::new(r"C:\hurl-not-found\a\..\b\.\c")),
            Path::new(r"\\?\C:\hurl-not-found\b\c")
        );
        assert_eq!(
            absolute_path(Path::new(r"C:\hurl-not-found\..\..\..\a")),
            Path::new(r"\\?\C:\a")
        );
    }
}
