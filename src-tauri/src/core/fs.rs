//! Filesystem helpers shared by the services.

use std::{io, path::Path};

use log::warn;
use tokio::fs;
use uuid::Uuid;

/// Whether `path` is a directory, treating any error as "no".
pub(crate) async fn is_dir(path: &Path) -> bool {
    fs::metadata(path)
        .await
        .map(|metadata| metadata.is_dir())
        .unwrap_or(false)
}

/// Whether `path` is a file, treating any error as "no".
pub(crate) async fn is_file(path: &Path) -> bool {
    fs::metadata(path)
        .await
        .map(|metadata| metadata.is_file())
        .unwrap_or(false)
}

/// Recursively copies the contents of `source` into `target`.
///
/// The whole tree is copied on one blocking thread rather than one
/// `spawn_blocking` hop per entry, as `tokio::fs` would do.
pub(crate) async fn copy_dir_all(source: &Path, target: &Path) -> io::Result<()> {
    let source = source.to_path_buf();
    let target = target.to_path_buf();

    tokio::task::spawn_blocking(move || copy_dir_all_blocking(&source, &target))
        .await
        .map_err(io::Error::other)?
}

/// Blocking body of [`copy_dir_all`].
fn copy_dir_all_blocking(source: &Path, target: &Path) -> io::Result<()> {
    std::fs::create_dir_all(target)?;

    for entry in std::fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let entry_path = entry.path();
        let entry_target = target.join(entry.file_name());

        if file_type.is_dir() {
            copy_dir_all_blocking(&entry_path, &entry_target)?;
        } else if file_type.is_file() {
            std::fs::copy(&entry_path, &entry_target)?;
        } else {
            warn!(
                "skipping `{}`: unsupported file type while copying `{}`",
                entry_path.display(),
                source.display()
            );
        }
    }

    Ok(())
}

/// Replaces `target` with a copy of `source`, leaving `source` untouched.
///
/// The copy is staged next to `target` so the swap is two renames in the same
/// directory, and a failed swap restores the previous directory.
pub(crate) async fn replace_dir(source: &Path, target: &Path) -> io::Result<()> {
    let (parent, name) = target.parent().zip(target.file_name()).ok_or_else(|| {
        io::Error::other(format!(
            "cannot replace `{}`: it needs a parent directory and a name",
            target.display()
        ))
    })?;

    let name = name.to_string_lossy().into_owned();
    let token = Uuid::new_v4();
    let staged = parent.join(format!(".{name}.new-{token}"));
    let previous = parent.join(format!(".{name}.old-{token}"));

    if let Err(error) = copy_dir_all(source, &staged).await {
        remove_dir_if_present(&staged).await;
        return Err(error);
    }

    let had_previous = match fs::rename(target, &previous).await {
        Ok(()) => true,
        Err(error) if error.kind() == io::ErrorKind::NotFound => false,
        Err(error) => {
            remove_dir_if_present(&staged).await;
            return Err(error);
        }
    };

    if let Err(error) = fs::rename(&staged, target).await {
        if had_previous {
            if let Err(restore_error) = fs::rename(&previous, target).await {
                warn!(
                    "failed to restore `{}` from `{}`: {restore_error}",
                    target.display(),
                    previous.display()
                );
            }
        }

        remove_dir_if_present(&staged).await;

        return Err(error);
    }

    if had_previous {
        if let Err(error) = fs::remove_dir_all(&previous).await {
            warn!(
                "failed to remove the previous directory at `{}`: {error}",
                previous.display()
            );
        }
    }

    Ok(())
}

/// Removes a directory, ignoring a missing one.
async fn remove_dir_if_present(path: &Path) {
    if let Err(error) = fs::remove_dir_all(path).await {
        if error.kind() != io::ErrorKind::NotFound {
            warn!("failed to remove `{}`: {error}", path.display());
        }
    }
}
