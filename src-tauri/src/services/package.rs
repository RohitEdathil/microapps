//! Import and export of apps as `.mapp` zip packages.

use std::{
    env, fs as std_fs,
    io::{self, Read, Seek, Write},
    path::Path,
};

use log::warn;
use serde_json::Value;
use tokio::fs;
use uuid::Uuid;
use zip::{CompressionMethod, ZipArchive, ZipWriter, write::SimpleFileOptions};

use crate::{
    core::{
        context::Context,
        file_server::INDEX_FILE,
        fs::{copy_dir_all, copy_file, is_file, remove_file_if_present, replace_file},
    },
    services::{
        apps::{self, AppMetadata, METADATA_FILE, SOURCE_DIRECTORY, ensure_app_exists},
        database::DATABASE_FILE,
        settings::{self, SETTINGS_FILE},
    },
};

/// Extension used for exported app packages.
pub const PACKAGE_EXTENSION: &str = "mapp";

/// Most entries an imported package may contain.
const MAX_ENTRIES: usize = 10_000;

/// Most bytes an imported package may expand to.
const MAX_EXTRACTED_BYTES: u64 = 1024 * 1024 * 1024;

/// Writes an app to `destination`, optionally with its data and secrets.
pub async fn export(
    ctx: &Context,
    app_id: &str,
    include_data: bool,
    include_secrets: bool,
    destination: &Path,
) -> io::Result<()> {
    let app_dir = ensure_app_exists(ctx, app_id).await?;

    let settings_json = if include_data && is_file(&app_dir.join(SETTINGS_FILE)).await {
        let settings = settings::get(ctx, app_id, include_secrets).await?;
        Some(serde_json::to_string_pretty(&settings).map_err(io::Error::other)?)
    } else {
        None
    };

    let destination = destination.to_path_buf();

    tokio::task::spawn_blocking(move || {
        write_archive(&app_dir, &destination, include_data, settings_json)
    })
    .await
    .map_err(io::Error::other)?
}

/// Installs a package as a new app and returns its id.
///
/// The package is copied to a temporary directory while it is validated, so
/// the original file is left untouched.
pub async fn import(ctx: &Context, package_path: &Path) -> io::Result<String> {
    let staging_dir = env::temp_dir().join(format!("microapps-import-{}", Uuid::new_v4()));
    fs::create_dir_all(&staging_dir).await?;

    let result = import_staged(ctx, package_path, &staging_dir).await;

    if let Err(error) = fs::remove_dir_all(&staging_dir).await {
        if error.kind() != io::ErrorKind::NotFound {
            warn!(
                "failed to remove import staging directory `{}`: {error}",
                staging_dir.display()
            );
        }
    }

    result
}

/// Stages, validates and installs a package.
async fn import_staged(
    ctx: &Context,
    package_path: &Path,
    staging_dir: &Path,
) -> io::Result<String> {
    let staged_package = staging_dir.join(staged_package_name());
    copy_file(package_path, &staged_package).await?;

    let extracted_dir = staging_dir.join("extracted");
    let archive_path = staged_package.clone();
    let extraction_target = extracted_dir.clone();

    tokio::task::spawn_blocking(move || extract_and_validate(&archive_path, &extraction_target))
        .await
        .map_err(io::Error::other)??;

    let (id, app_dir) = apps::reserve_app_dir(ctx).await?;

    if let Err(error) = copy_dir_all(&extracted_dir, &app_dir).await {
        if let Err(cleanup_error) = fs::remove_dir_all(&app_dir).await {
            warn!(
                "failed to clean up incomplete app `{}`: {cleanup_error}",
                app_dir.display()
            );
        }

        return Err(error);
    }

    Ok(id)
}

/// Name of the package while it is inside the import staging directory.
fn staged_package_name() -> String {
    format!("package.{PACKAGE_EXTENSION}")
}

/// Writes the app to a temporary file and replaces the destination atomically.
fn write_archive(
    app_dir: &Path,
    destination: &Path,
    include_data: bool,
    settings_json: Option<String>,
) -> io::Result<()> {
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    let temporary = parent.join(format!(
        ".microapps-export-{}.{}",
        Uuid::new_v4(),
        PACKAGE_EXTENSION
    ));

    let result = write_archive_to(app_dir, &temporary, include_data, settings_json.as_deref());

    if let Err(error) = result {
        remove_file_if_present(&temporary);
        return Err(error);
    }

    if let Err(error) = replace_file(&temporary, destination) {
        remove_file_if_present(&temporary);
        return Err(error);
    }

    Ok(())
}

/// Writes the archive contents to `destination`.
fn write_archive_to(
    app_dir: &Path,
    destination: &Path,
    include_data: bool,
    settings_json: Option<&str>,
) -> io::Result<()> {
    let file = std_fs::File::create(destination)?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .unix_permissions(0o644);

    add_file(
        &mut zip,
        options,
        &app_dir.join(METADATA_FILE),
        Path::new(METADATA_FILE),
    )?;
    add_tree(&mut zip, options, app_dir, &app_dir.join(SOURCE_DIRECTORY))?;

    if include_data {
        let database_path = app_dir.join(DATABASE_FILE);

        if database_path.is_file() {
            add_file(&mut zip, options, &database_path, Path::new(DATABASE_FILE))?;
        }

        if let Some(contents) = settings_json {
            zip.start_file(SETTINGS_FILE, options)?;
            zip.write_all(contents.as_bytes())?;
        }
    }

    zip.finish()?;

    Ok(())
}

/// Adds every file under `current`, naming entries relative to `base`.
fn add_tree<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    options: SimpleFileOptions,
    base: &Path,
    current: &Path,
) -> io::Result<()> {
    if !current.is_dir() {
        return Ok(());
    }

    let mut entries = std_fs::read_dir(current)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let path = entry.path();
        let file_type = entry.file_type()?;

        if file_type.is_dir() {
            add_tree(zip, options, base, &path)?;
        } else if file_type.is_file() {
            let relative = path.strip_prefix(base).map_err(|_| {
                io::Error::other(format!(
                    "cannot archive `{}` outside `{}`",
                    path.display(),
                    base.display()
                ))
            })?;

            add_file(zip, options, &path, relative)?;
        }
    }

    Ok(())
}

/// Adds one file to the archive under a relative path.
fn add_file<W: Write + Seek>(
    zip: &mut ZipWriter<W>,
    options: SimpleFileOptions,
    source: &Path,
    relative: &Path,
) -> io::Result<()> {
    zip.start_file(zip_name(relative), options)?;

    let mut file = std_fs::File::open(source)?;
    io::copy(&mut file, zip)?;

    Ok(())
}

/// Formats a relative path with the forward slashes zip archives use.
fn zip_name(path: &Path) -> String {
    path.components()
        .map(|component| component.as_os_str().to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("/")
}

/// Extracts a package and checks its metadata and entry point.
fn extract_and_validate(archive_path: &Path, extracted_dir: &Path) -> io::Result<()> {
    std_fs::create_dir_all(extracted_dir)?;

    let file = std_fs::File::open(archive_path)?;
    let mut archive = ZipArchive::new(file)?;

    if archive.len() > MAX_ENTRIES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("package contains more than {MAX_ENTRIES} entries"),
        ));
    }

    let mut remaining_bytes = MAX_EXTRACTED_BYTES;

    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;

        let Some(relative) = entry.enclosed_name() else {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "package contains an entry with an unsafe path",
            ));
        };

        let target = extracted_dir.join(relative);

        if entry.is_dir() {
            std_fs::create_dir_all(&target)?;
        } else {
            if let Some(parent) = target.parent() {
                std_fs::create_dir_all(parent)?;
            }

            let mut output = std_fs::File::create(&target)?;
            copy_within_budget(&mut entry, &mut output, &mut remaining_bytes)?;
        }
    }

    validate_metadata(extracted_dir)?;

    let index = extracted_dir.join(SOURCE_DIRECTORY).join(INDEX_FILE);
    if !index.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("package is missing `{SOURCE_DIRECTORY}/{INDEX_FILE}`"),
        ));
    }

    Ok(())
}

/// Copies a zip entry into `output`, failing once `remaining` bytes run out.
fn copy_within_budget(
    entry: &mut impl Read,
    output: &mut impl Write,
    remaining: &mut u64,
) -> io::Result<()> {
    let mut buffer = [0u8; 64 * 1024];

    loop {
        let read = entry.read(&mut buffer)?;

        if read == 0 {
            return Ok(());
        }

        *remaining = (*remaining).checked_sub(read as u64).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "package expands beyond the size limit",
            )
        })?;

        output.write_all(&buffer[..read])?;
    }
}

/// Validates `metadata.json` and clears the imported view timestamp.
fn validate_metadata(extracted_dir: &Path) -> io::Result<()> {
    let metadata_path = extracted_dir.join(METADATA_FILE);

    if !metadata_path.is_file() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("package is missing `{METADATA_FILE}`"),
        ));
    }

    let contents = std_fs::read_to_string(&metadata_path)?;
    let invalid = |error: serde_json::Error| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("package has an invalid `{METADATA_FILE}`: {error}"),
        )
    };

    serde_json::from_str::<AppMetadata>(&contents).map_err(invalid)?;

    let mut metadata: Value = serde_json::from_str(&contents).map_err(invalid)?;
    let name = metadata
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default();

    if name.trim().is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("package `{METADATA_FILE}` must name the app"),
        ));
    }

    if let Some(object) = metadata.as_object_mut() {
        object.remove("last_viewed_at");
    }

    let contents = serde_json::to_string_pretty(&metadata).map_err(io::Error::other)?;
    std_fs::write(metadata_path, contents)
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::path::{Path, PathBuf};

    use serde_json::Value;
    use uuid::Uuid;

    use super::*;
    use crate::{
        core::store::APPS_DIRECTORY,
        services::{
            apps::{self, APP_ID_PREFIX},
            network::{NetworkDomain, NetworkSecret, NetworkSettings},
            settings::{self, AppSettings},
        },
    };

    fn temp_data_dir() -> PathBuf {
        std::env::temp_dir().join(format!(
            "microapps-package-test-{}-{}",
            std::process::id(),
            Uuid::new_v4()
        ))
    }

    fn context(data_dir: &Path) -> Context {
        Context::for_test(data_dir)
    }

    fn write_base_app(base_app_dir: &Path) {
        std_fs::create_dir_all(base_app_dir.join(SOURCE_DIRECTORY)).expect("create base src");
        std_fs::write(base_app_dir.join(METADATA_FILE), r#"{"name":"New App"}"#)
            .expect("write base metadata");
        std_fs::write(
            base_app_dir.join(SOURCE_DIRECTORY).join("index.html"),
            "<h1>New App</h1>",
        )
        .expect("write base index");
    }

    fn create_app(ctx: &Context, name: &str) -> apps::App {
        tauri::async_runtime::block_on(apps::create(ctx, name, "Description")).expect("create app")
    }

    fn write_app_data(ctx: &Context, data_dir: &Path, app_id: &str) {
        let app_dir = data_dir.join(APPS_DIRECTORY).join(app_id);

        std_fs::write(app_dir.join(DATABASE_FILE), b"sqlite data").expect("write database");
        std_fs::write(
            app_dir.join(SOURCE_DIRECTORY).join("app.js"),
            "console.log('hello');",
        )
        .expect("write source file");

        tauri::async_runtime::block_on(settings::put(
            ctx,
            app_id,
            AppSettings {
                network: NetworkSettings {
                    domains: vec![NetworkDomain {
                        domain: "api.example.com".to_owned(),
                        secrets: vec![NetworkSecret {
                            name: "token".to_owned(),
                            value: "abc123".to_owned(),
                        }],
                    }],
                },
                ..AppSettings::default()
            },
        ))
        .expect("write settings");
    }

    fn read_zip_entry(path: &Path, name: &str) -> String {
        let mut archive =
            ZipArchive::new(std_fs::File::open(path).expect("open package")).expect("read package");
        let mut entry = archive.by_name(name).expect("package entry");
        let mut contents = String::new();
        entry.read_to_string(&mut contents).expect("read entry");

        contents
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = std_fs::File::create(path).expect("create package");
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();

        for (name, contents) in entries {
            zip.start_file(*name, options).expect("start entry");
            zip.write_all(contents).expect("write entry");
        }

        zip.finish().expect("finish package");
    }

    #[test]
    fn exports_and_imports_an_app_with_redacted_data() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&data_dir.join("base_app"));

        let ctx = context(&data_dir);
        let app = create_app(&ctx, "Exported App");
        write_app_data(&ctx, &data_dir, &app.id);

        let package_path = data_dir.join("exported.mapp");
        tauri::async_runtime::block_on(export(&ctx, &app.id, true, false, &package_path))
            .expect("export app");

        let mut archive = ZipArchive::new(std_fs::File::open(&package_path).expect("open package"))
            .expect("read package");
        let names = (0..archive.len())
            .map(|index| {
                archive
                    .by_index(index)
                    .expect("package entry")
                    .name()
                    .expect("entry name")
                    .to_string()
            })
            .collect::<Vec<_>>();
        assert!(names.contains(&METADATA_FILE.to_owned()));
        assert!(names.contains(&format!("{SOURCE_DIRECTORY}/{INDEX_FILE}")));
        assert!(names.contains(&format!("{SOURCE_DIRECTORY}/app.js")));
        assert!(names.contains(&DATABASE_FILE.to_owned()));
        assert!(names.contains(&SETTINGS_FILE.to_owned()));

        let exported_settings = read_zip_entry(&package_path, SETTINGS_FILE);
        assert!(exported_settings.contains("\"name\": \"token\""));
        assert!(exported_settings.contains("\"value\": \"\""));
        assert!(!exported_settings.contains("abc123"));

        let imported_id =
            tauri::async_runtime::block_on(import(&ctx, &package_path)).expect("import package");
        assert_ne!(imported_id, app.id);
        assert!(
            package_path.is_file(),
            "a successful import leaves the original package in place"
        );

        let imported_dir = data_dir.join(APPS_DIRECTORY).join(&imported_id);
        assert!(
            imported_dir
                .join(SOURCE_DIRECTORY)
                .join(INDEX_FILE)
                .is_file()
        );
        assert!(imported_dir.join(SOURCE_DIRECTORY).join("app.js").is_file());
        assert_eq!(
            std_fs::read(imported_dir.join(DATABASE_FILE)).expect("read imported database"),
            b"sqlite data"
        );

        let metadata: Value = serde_json::from_str(
            &std_fs::read_to_string(imported_dir.join(METADATA_FILE)).expect("read metadata"),
        )
        .expect("parse metadata");
        assert_eq!(metadata["name"], "Exported App");
        assert!(metadata.get("last_viewed_at").is_none());

        let imported_settings =
            tauri::async_runtime::block_on(settings::get(&ctx, &imported_id, true))
                .expect("read imported settings");
        assert_eq!(
            imported_settings.network.domains[0].domain,
            "api.example.com"
        );
        assert_eq!(
            imported_settings.network.domains[0].secrets[0].name,
            "token"
        );
        assert_eq!(imported_settings.network.domains[0].secrets[0].value, "");

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn exports_secrets_when_requested() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&data_dir.join("base_app"));

        let ctx = context(&data_dir);
        let app = create_app(&ctx, "Secret App");
        write_app_data(&ctx, &data_dir, &app.id);

        let package_path = data_dir.join("with-secrets.mapp");
        tauri::async_runtime::block_on(export(&ctx, &app.id, true, true, &package_path))
            .expect("export app");

        let exported_settings = read_zip_entry(&package_path, SETTINGS_FILE);
        assert!(exported_settings.contains("abc123"));

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn exports_without_data_omits_the_database_and_settings() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&data_dir.join("base_app"));

        let ctx = context(&data_dir);
        let app = create_app(&ctx, "Code Only");
        write_app_data(&ctx, &data_dir, &app.id);

        let package_path = data_dir.join("code-only.mapp");
        tauri::async_runtime::block_on(export(&ctx, &app.id, false, false, &package_path))
            .expect("export app");

        let mut archive = ZipArchive::new(std_fs::File::open(&package_path).expect("open package"))
            .expect("read package");
        let names = (0..archive.len())
            .map(|index| {
                archive
                    .by_index(index)
                    .expect("package entry")
                    .name()
                    .expect("entry name")
                    .to_string()
            })
            .collect::<Vec<_>>();
        assert!(names.contains(&METADATA_FILE.to_owned()));
        assert!(names.contains(&format!("{SOURCE_DIRECTORY}/{INDEX_FILE}")));
        assert!(!names.contains(&DATABASE_FILE.to_owned()));
        assert!(!names.contains(&SETTINGS_FILE.to_owned()));

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_packages_without_an_index_and_keeps_the_file() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&data_dir.join("base_app"));

        let ctx = context(&data_dir);
        let package_path = data_dir.join("broken.mapp");
        write_zip(
            &package_path,
            &[(METADATA_FILE, br#"{"name":"Broken"}"#.as_slice())],
        );

        let error = tauri::async_runtime::block_on(import(&ctx, &package_path))
            .expect_err("package without an index must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(
            package_path.is_file(),
            "a failed import leaves the package in its original location"
        );

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_flat_packages() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&data_dir.join("base_app"));

        let ctx = context(&data_dir);
        let package_path = data_dir.join("flat.mapp");
        write_zip(
            &package_path,
            &[
                (METADATA_FILE, br#"{"name":"Flat"}"#.as_slice()),
                (INDEX_FILE, b"<h1>Flat</h1>".as_slice()),
            ],
        );

        let error = tauri::async_runtime::block_on(import(&ctx, &package_path))
            .expect_err("flat packages must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(package_path.is_file());

        let imported = format!("{APP_ID_PREFIX}{}", Uuid::new_v4());
        assert!(!data_dir.join(APPS_DIRECTORY).join(imported).exists());

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn rejects_packages_with_too_many_entries() {
        let data_dir = temp_data_dir();
        std_fs::create_dir_all(data_dir.join(APPS_DIRECTORY)).expect("create apps dir");
        write_base_app(&data_dir.join("base_app"));

        let ctx = context(&data_dir);
        let package_path = data_dir.join("many.mapp");
        let file = std_fs::File::create(&package_path).expect("create package");
        let mut zip = ZipWriter::new(file);
        let options = SimpleFileOptions::default();

        for index in 0..=MAX_ENTRIES {
            zip.start_file(format!("file-{index}"), options)
                .expect("start entry");
        }

        zip.finish().expect("finish package");

        let error = tauri::async_runtime::block_on(import(&ctx, &package_path))
            .expect_err("packages with too many entries must fail");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert!(package_path.is_file());

        std_fs::remove_dir_all(&data_dir).expect("clean up temp data dir");
    }

    #[test]
    fn stops_extracting_past_the_size_budget() {
        struct Chunked<'a> {
            data: &'a [u8],
            chunk: usize,
        }

        impl Read for Chunked<'_> {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                let len = self.data.len().min(buffer.len()).min(self.chunk);

                buffer[..len].copy_from_slice(&self.data[..len]);
                self.data = &self.data[len..];

                Ok(len)
            }
        }

        let mut input = Chunked {
            data: &[0u8; 12],
            chunk: 4,
        };
        let mut output = Vec::new();
        let mut remaining = 8u64;

        let error = copy_within_budget(&mut input, &mut output, &mut remaining)
            .expect_err("the size budget must stop extraction");
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(output.len(), 8);
        assert_eq!(remaining, 0);
    }
}
