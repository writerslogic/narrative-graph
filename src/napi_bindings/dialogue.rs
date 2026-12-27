use super::document::{DocumentTask, NapiDocumentAnalysis};
use super::evidence::NapiResolvedEvidence;
use super::speaker::model_failure;
use super::NapiOptions;
use crate::dialogue_model::DialogueModel;
use napi::bindgen_prelude::{AsyncTask, Buffer, External};
use napi::Task;
use napi_derive::napi;
use std::sync::Arc;

#[napi(ts_return_type = "unknown")]
pub fn load_dialogue_model(directory: String) -> napi::Result<External<Arc<DialogueModel>>> {
    DialogueModel::load(directory)
        .map(|model| External::new(Arc::new(model)))
        .map_err(model_failure)
}

#[napi(ts_return_type = "unknown")]
pub fn dialogue_model_from_bytes(
    manifest: Buffer,
    model: Buffer,
    tokenizer: Buffer,
) -> napi::Result<External<Arc<DialogueModel>>> {
    DialogueModel::from_bytes(&manifest, &model, &tokenizer)
        .map(|model| External::new(Arc::new(model)))
        .map_err(model_failure)
}

/// `analyzeDocumentNapi` with the speakers that the model and Graph find together.
#[napi]
pub fn analyze_document_with_model_napi(
    #[napi(ts_arg_type = "unknown")] model: &External<Arc<DialogueModel>>,
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<NapiDocumentAnalysis> {
    DocumentTask::new(text, opts, evidence)?
        .with_model(Arc::clone(model))
        .compute()
}

#[napi(ts_return_type = "Promise<NapiDocumentAnalysis>")]
pub fn analyze_document_with_model_async_napi(
    #[napi(ts_arg_type = "unknown")] model: &External<Arc<DialogueModel>>,
    text: String,
    opts: Option<NapiOptions>,
    evidence: Option<NapiResolvedEvidence>,
) -> napi::Result<AsyncTask<DocumentTask>> {
    let task = DocumentTask::new(text, opts, evidence)?;
    Ok(AsyncTask::new(task.with_model(Arc::clone(model))))
}
