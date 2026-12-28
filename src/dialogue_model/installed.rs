//! Finds the dialogue model on this machine, so that a caller need not say where it is.

use super::DialogueModel;
use crate::narrative_model::NarrativeModelError;
use crate::{Context, DocumentAnalysis, Language, Options};
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

/// The environment variable that names the model's folder, or is `off`.
const VARIABLE: &str = "NARRATIVE_GRAPH_MODEL";
const FOLDER: &str = "dialogue-model";

/// The model last found and the folder it came from.
static LOADED: Mutex<Option<(PathBuf, Arc<DialogueModel>)>> = Mutex::new(None);

/// The folder to read: the chosen one, whether or not it exists, or else the first of `usual` that
/// holds a model.
fn folder(chosen: Option<OsString>, usual: impl Iterator<Item = PathBuf>) -> Option<PathBuf> {
    match chosen.filter(|chosen| !chosen.is_empty()) {
        Some(chosen) => (chosen != "off").then(|| chosen.into()),
        None => usual
            .map(|parent| parent.join(FOLDER))
            .find(|folder| folder.join("manifest.json").is_file()),
    }
}

/// The folder of the running program, then the user's data folder for this library.
fn usual() -> impl Iterator<Item = PathBuf> {
    let beside = std::env::current_exe()
        .ok()
        .and_then(|program| Some(program.parent()?.to_path_buf()));
    let under = |variable: &str, rest: &str| {
        let root = std::env::var_os(variable).filter(|root| !root.is_empty())?;
        Some(PathBuf::from(root).join(rest))
    };
    let data = if cfg!(windows) {
        under("LOCALAPPDATA", "")
    } else if cfg!(target_os = "macos") {
        under("HOME", "Library/Application Support")
    } else {
        under("XDG_DATA_HOME", "").or_else(|| under("HOME", ".local/share"))
    };
    beside
        .into_iter()
        .chain(data.map(|data| data.join("narrative-graph")))
}

impl DialogueModel {
    /// The model installed on this machine, or `None` when there is none.
    ///
    /// The environment variable `NARRATIVE_GRAPH_MODEL` names its folder, or is `off` to go without.
    /// Otherwise it is a folder `dialogue-model` beside the running program, or in the user's data
    /// folder: `~/.local/share/narrative-graph` on Linux, `~/Library/Application Support/narrative-graph`
    /// on macOS and `%LOCALAPPDATA%\\narrative-graph` on Windows. It is loaded once and shared.
    ///
    /// # Errors
    ///
    /// Fails as [`DialogueModel::load`] does when the folder is there but the model in it is damaged,
    /// and when `NARRATIVE_GRAPH_MODEL` names a folder without one.
    pub fn installed() -> Result<Option<Arc<Self>>, NarrativeModelError> {
        Self::installed_beside(None)
    }

    /// [`DialogueModel::installed`], with a folder in `package` before the usual ones.
    pub(crate) fn installed_beside(
        package: Option<PathBuf>,
    ) -> Result<Option<Arc<Self>>, NarrativeModelError> {
        let usual = package.into_iter().chain(usual());
        let Some(folder) = folder(std::env::var_os(VARIABLE), usual) else {
            return Ok(None);
        };
        // Held while loading, so that callers who arrive together do not each load a copy. A panic
        // leaves the last model in place, which is still whole.
        let mut loaded = LOADED.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((from, model)) = &*loaded {
            if *from == folder {
                return Ok(Some(Arc::clone(model)));
            }
        }
        let model = Arc::new(Self::load(&folder)?);
        *loaded = Some((folder, Arc::clone(&model)));
        Ok(Some(model))
    }

    /// Analyze a document with the speakers that this model and Graph find together.
    ///
    /// # Errors
    ///
    /// Fails as [`DialogueModel::read`] does.
    pub fn analyze_document(
        &self,
        text: &str,
        opts: &Options,
        context: Context,
    ) -> Result<DocumentAnalysis, NarrativeModelError> {
        let context = self.read(text, opts, context)?;
        analyze(text, opts, &context)
    }
}

/// Analyze a document as well as this machine can: with the [installed model](DialogueModel::installed)
/// where there is one and the text is English, and otherwise with Graph alone, which leaves more lines
/// without a speaker. The model takes about a second for 1,000 words, and Graph alone a hundredth of that.
///
/// ```no_run
/// use narrative_graph::{read_document, Context, Options};
///
/// let text = std::fs::read_to_string("chapter.txt")?;
/// let document = read_document(&text, &Options::default(), Context::default())?;
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
///
/// # Errors
///
/// Fails when the installed model is damaged, when the context is cancelled, or on a text or options that
/// Graph rejects.
pub fn read_document(
    text: &str,
    opts: &Options,
    context: Context,
) -> Result<DocumentAnalysis, NarrativeModelError> {
    let model = match opts.language {
        Language::English => DialogueModel::installed()?,
        _ => None,
    };
    match model {
        Some(model) => model.analyze_document(text, opts, context),
        None => analyze(text, opts, &context),
    }
}

fn analyze(
    text: &str,
    opts: &Options,
    context: &Context,
) -> Result<DocumentAnalysis, NarrativeModelError> {
    crate::analyze_document_in(text, opts, context)
        .map_err(|error| super::failed(&error, "dialogue_text_analysis"))
}

#[cfg(test)]
mod tests {
    use super::{folder, FOLDER};
    use std::path::PathBuf;

    #[test]
    fn a_chosen_folder_goes_before_the_usual_ones_and_off_before_both() {
        let root = std::env::temp_dir().join(format!("narrative-graph-{}", std::process::id()));
        let (empty, full) = (root.join("empty"), root.join("full"));
        std::fs::create_dir_all(empty.join(FOLDER)).unwrap();
        std::fs::create_dir_all(full.join(FOLDER)).unwrap();
        std::fs::write(full.join(FOLDER).join("manifest.json"), "{}").unwrap();
        let usual = || [empty.clone(), full.clone()].into_iter();
        let found = Some(full.join(FOLDER));
        assert_eq!(folder(None, usual()), found);
        assert_eq!(folder(Some("".into()), usual()), found);
        assert_eq!(folder(Some("off".into()), usual()), None);
        assert_eq!(
            folder(Some("gone".into()), usual()),
            Some(PathBuf::from("gone"))
        );
        assert_eq!(folder(None, [empty.clone()].into_iter()), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
