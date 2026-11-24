//! Draft editing sessions for app source code.

use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
};

use log::warn;
use regex::RegexBuilder;
use rmcp::schemars;
use serde::Serialize;
use tokio::{
    fs,
    io::{AsyncBufReadExt, BufReader},
};

use crate::{
    core::{
        config::Config,
        file_server,
        fs::{copy_dir_all, is_dir, replace_dir},
        store::SESSIONS_DIRECTORY,
    },
    services::apps::{AppService, SOURCE_DIRECTORY, is_valid_app_id},
};

/// An app edit in progress.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct Session {
    /// Id of the app being edited, for example `microapp:<uuid>`.
    pub app_id: String,
    /// URL that serves the edited app.
    pub source_url: String,
}

/// One entry returned by [`EditorService::list_dir`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct DirEntry {
    /// Name of the entry, without any parent path.
    pub name: String,
    /// Whether the entry is a file or a directory.
    pub kind: EntryKind,
    /// Size in bytes, set for files only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

/// Kind of a directory entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum EntryKind {
    File,
    Dir,
}

/// Most matches [`EditorService::grep`] returns before truncating.
const MAX_GREP_MATCHES: usize = 200;

/// One line match returned by [`EditorService::grep`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct GrepMatch {
    /// Path relative to the app root.
    pub path: String,
    /// One-based line number.
    pub line: usize,
    /// One-based character column of the match.
    pub column: usize,
    /// Full text of the matching line.
    pub text: String,
}

/// Matches returned by [`EditorService::grep`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct GrepResult {
    pub matches: Vec<GrepMatch>,
    /// Whether more matches existed beyond [`MAX_GREP_MATCHES`].
    pub truncated: bool,
}

/// Service that owns draft editing sessions.
///
/// A session is identified by the app it edits, so an app never has two.
#[derive(Clone)]
pub struct EditorService {
    sessions_dir: PathBuf,
}

impl EditorService {
    /// Creates an editor backed by the configured data store.
    pub fn new(config: &Config) -> Self {
        Self {
            sessions_dir: config.data_dir.join(SESSIONS_DIRECTORY),
        }
    }

    /// Starts editing an app by copying its source into a new session.
    pub async fn start_session(&self, apps: &AppService, app_id: &str) -> io::Result<Session> {
        let source_dir = apps.source_dir(app_id)?;

        if !is_dir(&source_dir).await {
            warn!(
                "app `{app_id}` has no source directory at `{}`",
                source_dir.display()
            );

            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{app_id}` not found"),
            ));
        }

        let session_dir = self.session_dir(app_id)?;
        let session_src_dir = self.session_source_dir(app_id)?;

        if is_dir(&session_dir).await {
            fs::remove_dir_all(&session_dir).await?;
        }

        fs::create_dir_all(&session_dir).await?;

        if let Err(error) = copy_dir_all(&source_dir, &session_src_dir).await {
            if let Err(cleanup_error) = fs::remove_dir_all(&session_dir).await {
                warn!(
                    "failed to clean up incomplete session `{}`: {cleanup_error}",
                    session_dir.display()
                );
            }

            return Err(error);
        }

        Ok(Session {
            app_id: app_id.to_owned(),
            source_url: file_server::build_session_url(app_id),
        })
    }

    /// Returns the open session for an app.
    pub async fn get_session(&self, app_id: &str) -> io::Result<Session> {
        self.require_session(app_id).await?;

        Ok(Session {
            app_id: app_id.to_owned(),
            source_url: file_server::build_session_url(app_id),
        })
    }

    /// Reads `limit` lines starting at zero-based `offset`; `None` reads to EOF.
    pub async fn read_file(
        &self,
        app_id: &str,
        path: &str,
        offset: usize,
        limit: Option<usize>,
    ) -> io::Result<String> {
        let target = self.resolve_file(app_id, path).await?;

        if offset == 0 && limit.is_none() {
            return String::from_utf8(fs::read(&target).await?).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("`{path}` is not valid UTF-8"),
                )
            });
        }

        let mut lines = BufReader::new(fs::File::open(target).await?).lines();

        for _ in 0..offset {
            if lines.next_line().await?.is_none() {
                return Ok(String::new());
            }
        }

        let max = limit.unwrap_or(usize::MAX);
        let mut selected = Vec::new();

        while selected.len() < max {
            match lines.next_line().await? {
                Some(line) => selected.push(line),
                None => break,
            }
        }

        Ok(selected.join("\n"))
    }

    /// Replaces `old_string`, returning the new file size.
    ///
    /// Without `replace_all` the string must occur exactly once.
    pub async fn edit_file(
        &self,
        app_id: &str,
        path: &str,
        old_string: &str,
        new_string: &str,
        replace_all: bool,
    ) -> io::Result<usize> {
        if old_string.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "`old_string` cannot be empty",
            ));
        }

        let contents = self.read_file(app_id, path, 0, None).await?;
        let matches = contents.matches(old_string).count();

        if matches == 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("`old_string` was not found in `{path}`"),
            ));
        }

        if !replace_all && matches > 1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "`old_string` matches {matches} times in `{path}`; include more surrounding \
                     context so it matches exactly once, or set `replace_all`"
                ),
            ));
        }

        let updated = if replace_all {
            contents.replace(old_string, new_string)
        } else {
            contents.replacen(old_string, new_string, 1)
        };

        self.write_file(app_id, path, &updated).await?;

        Ok(updated.len())
    }

    /// Writes a text file to an app's draft, creating parent directories.
    pub async fn write_file(&self, app_id: &str, path: &str, contents: &str) -> io::Result<()> {
        let root = self.require_session(app_id).await?;
        let target = root.join(relative_path(path)?);

        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).await?;
        }

        fs::write(&target, contents).await
    }

    /// Creates a directory in an app's draft.
    pub async fn create_dir(&self, app_id: &str, path: &str) -> io::Result<()> {
        let root = self.require_session(app_id).await?;

        fs::create_dir_all(root.join(relative_path(path)?)).await
    }

    /// Lists one directory in an app's draft, without recursing.
    ///
    /// An empty path lists the session root; results are directories first,
    /// then files, each group sorted by name.
    pub async fn list_dir(&self, app_id: &str, path: &str) -> io::Result<Vec<DirEntry>> {
        let root = self.require_session(app_id).await?;
        let directory = if path.is_empty() {
            root
        } else {
            root.join(relative_path(path)?)
        };

        let mut entries = Vec::new();
        let mut reader = fs::read_dir(&directory).await?;

        while let Some(entry) = reader.next_entry().await? {
            let file_type = entry.file_type().await?;

            let kind = if file_type.is_dir() {
                EntryKind::Dir
            } else if file_type.is_file() {
                EntryKind::File
            } else {
                warn!(
                    "skipping `{}`: unsupported file type in the draft for `{app_id}`",
                    entry.path().display()
                );
                continue;
            };

            let size = match kind {
                EntryKind::File => entry.metadata().await.ok().map(|metadata| metadata.len()),
                EntryKind::Dir => None,
            };

            entries.push(DirEntry {
                name: entry.file_name().to_string_lossy().into_owned(),
                kind,
                size,
            });
        }

        entries.sort_by(|a, b| {
            let a_dir = a.kind == EntryKind::Dir;
            let b_dir = b.kind == EntryKind::Dir;

            b_dir.cmp(&a_dir).then_with(|| a.name.cmp(&b.name))
        });

        Ok(entries)
    }

    /// Searches files in an app's draft for a regex, returning line matches.
    ///
    /// Empty `paths` searches the whole app. A lowercase pattern is matched
    /// case-insensitively; any uppercase makes it case-sensitive.
    pub async fn grep(
        &self,
        app_id: &str,
        paths: &[String],
        pattern: &str,
    ) -> io::Result<GrepResult> {
        if pattern.is_empty() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "`pattern` cannot be empty",
            ));
        }

        let regex = RegexBuilder::new(pattern)
            .case_insensitive(!pattern.chars().any(char::is_uppercase))
            .build()
            .map_err(|error| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("invalid pattern: {error}"),
                )
            })?;

        let root = self.require_session(app_id).await?;
        let requested = if paths.is_empty() {
            vec![String::new()]
        } else {
            paths.to_vec()
        };

        let mut files = Vec::new();
        let mut seen = HashSet::new();

        for path in &requested {
            let target = if path.is_empty() {
                root.clone()
            } else {
                root.join(relative_path(path)?)
            };

            match fs::symlink_metadata(&target).await {
                Ok(_) => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotFound,
                        format!("`{path}` was not found"),
                    ));
                }
                Err(error) => return Err(error),
            }

            self.collect_files(&target, &mut files, &mut seen).await?;
        }

        files.sort();

        let mut matches = Vec::new();
        let mut truncated = false;

        'files: for file in files {
            let Ok(contents) = fs::read(&file).await else {
                continue;
            };
            let Ok(contents) = String::from_utf8(contents) else {
                continue;
            };

            if contents.contains('\0') {
                continue;
            }

            let path = file
                .strip_prefix(&root)
                .unwrap_or(&file)
                .to_string_lossy()
                .replace('\\', "/");

            for (index, line) in contents.lines().enumerate() {
                for found in regex.find_iter(line) {
                    if matches.len() == MAX_GREP_MATCHES {
                        truncated = true;
                        break 'files;
                    }

                    matches.push(GrepMatch {
                        path: path.clone(),
                        line: index + 1,
                        column: line[..found.start()].chars().count() + 1,
                        text: line.to_owned(),
                    });
                }
            }
        }

        Ok(GrepResult { matches, truncated })
    }

    /// Publishes a draft by replacing the app's source with it.
    pub async fn save(&self, apps: &AppService, app_id: &str) -> io::Result<Session> {
        let draft_dir = self.session_source_dir(app_id)?;

        if !is_dir(&draft_dir).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{app_id}` is not being edited"),
            ));
        }

        replace_dir(&draft_dir, &apps.source_dir(app_id)?).await?;

        Ok(Session {
            app_id: app_id.to_owned(),
            source_url: file_server::build_session_url(app_id),
        })
    }

    /// Ends a session and deletes its draft.
    pub async fn end_session(&self, app_id: &str) -> io::Result<()> {
        let session_dir = self.session_dir(app_id)?;

        if !is_dir(&session_dir).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{app_id}` is not being edited"),
            ));
        }

        fs::remove_dir_all(session_dir).await
    }

    /// Deletes an app's draft session, if one is open.
    ///
    /// [`AppService::delete`] calls this so deleting an app leaves no copy
    /// behind.
    pub async fn discard_session(&self, app_id: &str) -> io::Result<()> {
        let session_dir = self.session_dir(app_id)?;

        match fs::remove_dir_all(&session_dir).await {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// Directory that holds an app's draft source, for the protocol to serve.
    ///
    /// The id is validated but the directory is not checked.
    pub fn session_source_dir(&self, app_id: &str) -> io::Result<PathBuf> {
        Ok(self.session_dir(app_id)?.join(SOURCE_DIRECTORY))
    }

    /// Resolves a path to an existing file inside an app's draft.
    async fn resolve_file(&self, app_id: &str, path: &str) -> io::Result<PathBuf> {
        let root = self.require_session(app_id).await?;
        let target = root.join(relative_path(path)?);

        if !fs::metadata(&target).await?.is_file() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("`{path}` is not a file"),
            ));
        }

        Ok(target)
    }

    /// Collects regular files under `target`, skipping symlinks.
    async fn collect_files(
        &self,
        target: &Path,
        files: &mut Vec<PathBuf>,
        seen: &mut HashSet<PathBuf>,
    ) -> io::Result<()> {
        let mut pending = vec![target.to_path_buf()];

        while let Some(path) = pending.pop() {
            let metadata = fs::symlink_metadata(&path).await?;

            if metadata.file_type().is_symlink() {
                continue;
            }

            if metadata.is_file() {
                if seen.insert(path.clone()) {
                    files.push(path);
                }
            } else if metadata.is_dir() {
                let mut reader = fs::read_dir(&path).await?;

                while let Some(entry) = reader.next_entry().await? {
                    pending.push(entry.path());
                }
            }
        }

        Ok(())
    }

    /// Directory that holds one app's session.
    fn session_dir(&self, app_id: &str) -> io::Result<PathBuf> {
        if !is_valid_app_id(app_id) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("invalid app id `{app_id}`"),
            ));
        }

        Ok(self.sessions_dir.join(app_id))
    }

    /// Resolves an app's draft source, failing when the session is closed.
    async fn require_session(&self, app_id: &str) -> io::Result<PathBuf> {
        let root = self.session_source_dir(app_id)?;

        if !is_dir(&root).await {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("app `{app_id}` is not being edited; call start_session first"),
            ));
        }

        Ok(root)
    }
}

/// Normalizes an agent-supplied path into a relative path inside a session.
///
/// Rejects absolute paths, `..` and characters that would break the protocol.
fn relative_path(path: &str) -> io::Result<PathBuf> {
    let invalid = |reason: &str| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid path `{path}`: {reason}"),
        )
    };

    if path.starts_with('/') {
        return Err(invalid("path must be relative to the app root"));
    }

    let mut relative = PathBuf::new();

    for segment in path.split('/') {
        if segment.is_empty() || segment == "." {
            continue;
        }

        if segment == ".." {
            return Err(invalid("`..` is not allowed"));
        }

        if segment.contains(['\\', ':', '\0']) || segment.chars().any(char::is_control) {
            return Err(invalid("path segment contains an unsupported character"));
        }

        relative.push(segment);
    }

    if relative.as_os_str().is_empty() {
        return Err(invalid("path cannot be empty"));
    }

    Ok(relative)
}

#[cfg(test)]
mod tests {
    use std::{
        fs as std_fs,
        path::{Path, PathBuf},
    };

    use super::*;
    use crate::services::apps::APP_ID_PREFIX;
    use uuid::Uuid;

    fn temp_data_dir() -> PathBuf {
        std::env::temp_dir().join(format!(
            "microapps-editor-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ))
    }

    fn config(data_dir: &Path) -> Config {
        Config {
            data_dir: data_dir.to_path_buf(),
        }
    }

    fn app_service(data_dir: &Path) -> AppService {
        let config = config(data_dir);

        AppService::new(
            &config,
            data_dir.join("base_app"),
            EditorService::new(&config),
        )
    }

    /// Creates an app directory with a source file and returns its id.
    fn add_app(data_dir: &Path) -> String {
        let app_id = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let app_dir = data_dir.join("apps").join(&app_id);
        let source_dir = app_dir.join(SOURCE_DIRECTORY);

        std_fs::create_dir_all(&source_dir).expect("create source dir");
        std_fs::write(app_dir.join("metadata.json"), r#"{"name":"Test App"}"#)
            .expect("write metadata");
        std_fs::write(source_dir.join("index.html"), "<h1>live</h1>").expect("write index");

        app_id
    }

    fn read(path: &Path) -> String {
        std_fs::read_to_string(path).expect("read file")
    }

    #[test]
    fn starts_a_session_from_the_app_source() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        let session =
            tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
                .expect("start session");

        assert_eq!(session.app_id, app_id);
        assert!(session.source_url.contains("/editsession/"));
        assert!(session.source_url.ends_with("/index.html"));

        let draft = data_dir
            .join("sessions")
            .join(&app_id)
            .join(SOURCE_DIRECTORY)
            .join("index.html");
        assert_eq!(read(&draft), "<h1>live</h1>");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn replaces_a_previous_session() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));
        let apps = app_service(&data_dir);

        let session = tauri::async_runtime::block_on(editor.start_session(&apps, &app_id))
            .expect("start first session");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "draft.txt", "first"))
            .expect("write draft");

        let restarted = tauri::async_runtime::block_on(editor.start_session(&apps, &app_id))
            .expect("start second session");

        assert_eq!(restarted, session);
        assert!(
            tauri::async_runtime::block_on(editor.read_file(&app_id, "draft.txt", 0, None))
                .is_err(),
            "a new session must not inherit the previous draft"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn round_trips_written_files() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");

        tauri::async_runtime::block_on(editor.write_file(
            &app_id,
            "assets/scripts/app.js",
            "console.log('hi');",
        ))
        .expect("write nested file");

        let contents = tauri::async_runtime::block_on(editor.read_file(
            &app_id,
            "assets/scripts/app.js",
            0,
            None,
        ))
        .expect("read nested file");

        assert_eq!(contents, "console.log('hi');");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn reads_a_range_of_lines() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");
        tauri::async_runtime::block_on(editor.write_file(
            &app_id,
            "lines.txt",
            "one\ntwo\nthree\n",
        ))
        .expect("write file");

        let all = tauri::async_runtime::block_on(editor.read_file(&app_id, "lines.txt", 0, None))
            .expect("read whole file");
        assert_eq!(all, "one\ntwo\nthree\n");

        let page =
            tauri::async_runtime::block_on(editor.read_file(&app_id, "lines.txt", 1, Some(1)))
                .expect("read one line");
        assert_eq!(page, "two");

        let tail = tauri::async_runtime::block_on(editor.read_file(&app_id, "lines.txt", 2, None))
            .expect("read tail");
        assert_eq!(tail, "three");

        let past_end =
            tauri::async_runtime::block_on(editor.read_file(&app_id, "lines.txt", 10, None))
                .expect("read past end");
        assert_eq!(past_end, "");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn edits_one_occurrence_of_a_string() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");
        tauri::async_runtime::block_on(editor.write_file(
            &app_id,
            "app.js",
            "const a = 1;\nconst b = 2;\n",
        ))
        .expect("write file");

        tauri::async_runtime::block_on(editor.edit_file(
            &app_id,
            "app.js",
            "const b = 2;",
            "const b = 3;",
            false,
        ))
        .expect("edit file");

        assert_eq!(
            tauri::async_runtime::block_on(editor.read_file(&app_id, "app.js", 0, None))
                .expect("read file"),
            "const a = 1;\nconst b = 3;\n"
        );

        // A string that is absent or ambiguous is rejected.
        assert!(
            tauri::async_runtime::block_on(
                editor.edit_file(&app_id, "app.js", "missing", "no", false)
            )
            .is_err(),
            "an absent string must not edit the file"
        );
        assert!(
            tauri::async_runtime::block_on(
                editor.edit_file(&app_id, "app.js", "const", "let", false)
            )
            .is_err(),
            "an ambiguous string must not edit the file"
        );
        assert!(
            tauri::async_runtime::block_on(editor.edit_file(&app_id, "app.js", "", "no", false))
                .is_err(),
            "an empty string is rejected"
        );

        assert_eq!(
            tauri::async_runtime::block_on(editor.read_file(&app_id, "app.js", 0, None))
                .expect("read file"),
            "const a = 1;\nconst b = 3;\n",
            "rejected edits must leave the file unchanged"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn replaces_all_occurrences_when_requested() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "app.js", "let a;\nlet b;\n"))
            .expect("write file");

        tauri::async_runtime::block_on(editor.edit_file(&app_id, "app.js", "let", "const", true))
            .expect("edit all");

        assert_eq!(
            tauri::async_runtime::block_on(editor.read_file(&app_id, "app.js", 0, None))
                .expect("read file"),
            "const a;\nconst b;\n"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn greps_across_paths() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");
        tauri::async_runtime::block_on(editor.write_file(
            &app_id,
            "app.js",
            "const alpha = 1;\nlet Beta = 2;\n",
        ))
        .expect("write script");
        tauri::async_runtime::block_on(editor.write_file(
            &app_id,
            "styles/site.css",
            ".App { color: red; }\n",
        ))
        .expect("write stylesheet");

        let all = tauri::async_runtime::block_on(editor.grep(&app_id, &[], "alpha|App"))
            .expect("grep every file");
        assert_eq!(
            all.matches,
            [
                GrepMatch {
                    path: "app.js".into(),
                    line: 1,
                    column: 7,
                    text: "const alpha = 1;".into(),
                },
                GrepMatch {
                    path: "styles/site.css".into(),
                    line: 1,
                    column: 2,
                    text: ".App { color: red; }".into(),
                },
            ]
        );
        assert!(!all.truncated);

        // A lowercase pattern is case-insensitive; uppercase makes it sensitive.
        let smart = tauri::async_runtime::block_on(editor.grep(&app_id, &[], "beta"))
            .expect("grep lowercase");
        assert_eq!(smart.matches.len(), 1);

        let sensitive = tauri::async_runtime::block_on(editor.grep(&app_id, &[], "BETA"))
            .expect("grep uppercase");
        assert!(sensitive.matches.is_empty());

        // Paths narrow the search.
        let css =
            tauri::async_runtime::block_on(editor.grep(&app_id, &["styles".to_owned()], "App"))
                .expect("grep one directory");
        assert_eq!(css.matches.len(), 1);
        assert_eq!(css.matches[0].path, "styles/site.css");

        // Missing paths and invalid patterns are rejected.
        assert!(
            tauri::async_runtime::block_on(editor.grep(&app_id, &["missing".to_owned()], "x"))
                .is_err(),
            "a missing path must not be searched"
        );
        assert!(
            tauri::async_runtime::block_on(editor.grep(&app_id, &[], "(")).is_err(),
            "an invalid pattern is rejected"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn caps_grep_results() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");
        let lines = vec!["hit"; MAX_GREP_MATCHES + 5].join("\n");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "many.txt", &lines))
            .expect("write file");

        let result = tauri::async_runtime::block_on(editor.grep(&app_id, &[], "hit"))
            .expect("grep many matches");
        assert_eq!(result.matches.len(), MAX_GREP_MATCHES);
        assert!(result.truncated);

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn creates_and_lists_directories() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");

        tauri::async_runtime::block_on(editor.create_dir(&app_id, "assets/icons"))
            .expect("create directory");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "assets/logo.svg", "<svg/>"))
            .expect("write file");

        let assets = tauri::async_runtime::block_on(editor.list_dir(&app_id, "assets"))
            .expect("list assets");

        assert_eq!(
            assets
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            ["icons", "logo.svg"]
        );
        assert_eq!(assets[0].kind, EntryKind::Dir);
        assert_eq!(assets[1].kind, EntryKind::File);
        assert_eq!(assets[1].size, Some(6));

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_paths_outside_the_session() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");

        for path in [
            "../escape.txt",
            "assets/../../escape.txt",
            "/etc/passwd",
            "C:escape.txt",
            "assets\\escape.txt",
            "",
        ] {
            assert!(
                tauri::async_runtime::block_on(editor.write_file(&app_id, path, "no")).is_err(),
                "`{path}` should be rejected"
            );
        }

        assert!(
            !data_dir
                .join("sessions")
                .join(&app_id)
                .join("escape.txt")
                .exists(),
            "a rejected path must not write outside the draft"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_unknown_sessions() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(&data_dir).expect("create temp data dir");
        let unknown = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        let editor = EditorService::new(&config(&data_dir));

        assert!(
            tauri::async_runtime::block_on(editor.read_file(&unknown, "index.html", 0, None))
                .is_err(),
            "a session that was never started cannot be read"
        );
        assert!(editor.session_source_dir("not-an-app-id").is_err());

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn save_replaces_the_app_source() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));
        let apps = app_service(&data_dir);
        let app_source = data_dir.join("apps").join(&app_id).join(SOURCE_DIRECTORY);

        tauri::async_runtime::block_on(editor.start_session(&apps, &app_id))
            .expect("start session");

        std_fs::write(app_source.join("stale.txt"), "stale").expect("write stale file");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "index.html", "<h1>saved</h1>"))
            .expect("write draft");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "app.js", "// app"))
            .expect("write draft file");

        let saved =
            tauri::async_runtime::block_on(editor.save(&apps, &app_id)).expect("save session");

        assert_eq!(saved.app_id, app_id);
        assert_eq!(read(&app_source.join("index.html")), "<h1>saved</h1>");
        assert_eq!(read(&app_source.join("app.js")), "// app");
        assert!(
            !app_source.join("stale.txt").exists(),
            "save must replace the whole source directory"
        );

        // The session stays open and keeps its draft.
        assert_eq!(
            tauri::async_runtime::block_on(editor.read_file(&app_id, "index.html", 0, None))
                .expect("read draft"),
            "<h1>saved</h1>"
        );

        let leftovers = std_fs::read_dir(data_dir.join("apps").join(&app_id))
            .expect("read app dir")
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with('.'))
            .collect::<Vec<_>>();
        assert!(leftovers.is_empty(), "unexpected leftovers: {leftovers:?}");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn ends_a_session_and_deletes_the_draft() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));

        tauri::async_runtime::block_on(editor.start_session(&app_service(&data_dir), &app_id))
            .expect("start session");
        tauri::async_runtime::block_on(editor.write_file(&app_id, "draft.txt", "unsaved"))
            .expect("write draft");

        tauri::async_runtime::block_on(editor.end_session(&app_id)).expect("end session");

        assert!(!data_dir.join("sessions").join(&app_id).exists());
        assert!(
            tauri::async_runtime::block_on(editor.end_session(&app_id)).is_err(),
            "ending a closed session reports it is not open"
        );
        assert_eq!(
            read(
                &data_dir
                    .join("apps")
                    .join(&app_id)
                    .join(SOURCE_DIRECTORY)
                    .join("index.html")
            ),
            "<h1>live</h1>",
            "an unsaved draft must not reach the app"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn deleting_an_app_removes_its_session() {
        let data_dir = temp_data_dir();
        let app_id = add_app(&data_dir);
        let editor = EditorService::new(&config(&data_dir));
        let apps = app_service(&data_dir);

        tauri::async_runtime::block_on(editor.start_session(&apps, &app_id))
            .expect("start session");

        tauri::async_runtime::block_on(apps.delete(&app_id)).expect("delete app");

        assert!(!data_dir.join("sessions").join(&app_id).exists());

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }
}
