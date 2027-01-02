mod files;

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

static EXTRA_DIRECTORIES: OnceLock<Mutex<Vec<PathBuf>>> = OnceLock::new();

fn extra_dirs_store() -> &'static Mutex<Vec<PathBuf>> {
    EXTRA_DIRECTORIES.get_or_init(|| Mutex::new(Vec::new()))
}

/// Configures additional host-supplied folders searched for shared `.dnni` duration models.
pub fn set_extra_directories(dirs: Vec<PathBuf>) {
    if let Ok(mut guard) = extra_dirs_store().lock() {
        *guard = dirs;
    }
}

/// Returns host-configured duration model directories followed by the default RynthVX directory.
pub fn search_directories() -> Vec<PathBuf> {
    let mut dirs = extra_dirs_store()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    if let Ok(default_dir) = directory()
        && !dirs.iter().any(|existing| existing == &default_dir)
    {
        dirs.push(default_dir);
    }
    dirs
}

/// Folder of shared `.dnni` duration models for voices that ship without one.
pub fn directory() -> Result<PathBuf, String> {
    crate::platform::config_directory().map(|root| root.join("models").join("duration"))
}

pub const MISSING: &str = "No duration models found";

/// The optional duration predictor module. It is not part of a standard
/// install, so its absence reports that no duration model is available.
pub(crate) fn module_path() -> Result<PathBuf, String> {
    let path = directory()?.join("duration_predictor.wasm");
    if path.is_file() { Ok(path) } else { Err(MISSING.to_owned()) }
}

pub(crate) fn has_shared_files() -> bool {
    search_directories()
        .iter()
        .any(|root| model_files(root).is_ok_and(|files| !files.is_empty()))
}

/// Every `.dnni` file under `root`, searched recursively. A missing `root` has none.
pub fn model_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    collect_models(root, &mut paths)?;
    paths.sort();
    Ok(paths)
}

fn collect_models(folder: &Path, paths: &mut Vec<PathBuf>) -> io::Result<()> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    for entry in entries {
        let entry = entry?;
        let kind = entry.file_type()?;
        let path = entry.path();
        if kind.is_dir() {
            collect_models(&path, paths)?;
        } else if kind.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dnni")) {
            paths.push(path);
        }
    }
    Ok(())
}

/// Seed shared duration models from standalone DNNI files inside a voice library.
pub fn import_from(root: &Path) -> Result<usize, String> {
    crate::synthesis::voice::VoiceInventory::import_duration_models(root).map_err(|error| error.to_string())
}

/// Check that the bank can prepare with its local or shared duration model.
pub fn prepare_bank(directory: &Path) -> Result<(), String> {
    crate::synthesis::voice::VoiceInventory::prepare_duration_files(directory).map_err(|error| error.to_string())
}

pub(crate) use files::copy_into;
