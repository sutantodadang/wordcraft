//! The Android document picker implements the existing host byte-based file contract.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use craft::host::{FileError, Files, PendingPick, PickId, PickKind, PickRequest, Picked, Wake, WriteIntent};
use craft::platform::open::IntakeSender;
use jni::objects::{JByteArray, JObject, JString, JValue};
use jni::{Env, JavaVM, jni_sig, jni_str, native_method};

use crate::activity::{Activity, lock};

const MAX_FILE_BYTES: usize = 32 << 20;
static NEXT_PICK: AtomicU64 = AtomicU64::new(1);
static FILES: Mutex<Weak<AndroidFiles>> = Mutex::new(Weak::new());

pub(crate) struct AndroidFiles {
    activity: Activity,
    wake: Wake,
    intake: IntakeSender,
    picks: Mutex<HashMap<PickId, Pick>>,
}

struct Pick {
    request: PickRequest,
    answer: Option<Picked>,
}

impl AndroidFiles {
    pub(crate) fn is_document_handle(path: &Path) -> bool {
        path.starts_with("android-documents") && path.components().count() == 3
    }

    pub(crate) fn new(activity: Activity, wake: Wake, intake: IntakeSender) -> Arc<Self> {
        let files = Arc::new(Self { activity, wake, intake, picks: Mutex::new(HashMap::new()) });
        *lock(&FILES) = Arc::downgrade(&files);
        files
    }

    pub(crate) fn start_external_opens(&self) -> jni::errors::Result<()> {
        JavaVM::singleton()?.attach_current_thread_for_scope(|env| {
            env.call_method(self.activity.as_ref(), jni_str!("startExternalOpens"), jni_sig!(() -> void), &[])?;
            Ok(())
        })
    }

    fn start(&self, request: PickRequest, bytes: Option<&[u8]>) -> PickId {
        let id = PickId(NEXT_PICK.fetch_add(1, Ordering::Relaxed));
        let name = request.file_name.as_deref().and_then(|p| Path::new(p).file_name()).and_then(|n| n.to_str()).unwrap_or("Document.docx");
        let extensions = request.filters.iter().flat_map(|f| f.extensions.iter().map(String::as_str)).collect::<Vec<_>>().join(",");
        let kind = request.kind;
        lock(&self.picks).insert(id, Pick { request: request.clone(), answer: None });

        let answer = match (kind, bytes) {
            (PickKind::Open, None) => self.show_picker(id, "", &extensions, request.purpose == "document", None).err(),
            (PickKind::Save, Some(bytes)) if bytes.len() <= MAX_FILE_BYTES => {
                if request.save_as {
                    self.show_picker(id, name, "", true, Some(bytes)).err()
                } else {
                    self.update_document(id, request.file_name.as_deref().unwrap_or_default(), bytes).err()
                }
            }
            (PickKind::Save, Some(_)) => Some("The document exceeds the Android file size limit of 32 MiB.".into()),
            _ => Some("This file picker action is unavailable on Android.".into()),
        };
        if let Some(error) = answer {
            self.complete(id, Picked::Failed(error));
        }
        id
    }

    fn show_picker(&self, id: PickId, name: &str, extensions: &str, document: bool, bytes: Option<&[u8]>) -> Result<(), String> {
        let vm = JavaVM::singleton().map_err(|e| e.to_string())?;
        vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
            let name = JString::from_str(env, name)?;
            let extensions = JString::from_str(env, extensions)?;
            let bytes = bytes.map(|b| env.byte_array_from_slice(b)).transpose()?.unwrap_or_default();
            env.call_method(
                self.activity.as_ref(),
                jni_str!("pickDocument"),
                jni_sig!((id: jlong, name: JString, extensions: JString, document: jboolean, data: [jbyte]) -> void),
                &[
                    JValue::Long(id.0 as i64),
                    JValue::Object(name.as_ref()),
                    JValue::Object(extensions.as_ref()),
                    JValue::Bool(document),
                    JValue::Object(bytes.as_ref()),
                ],
            )?;
            Ok(())
        })
        .map_err(|e| e.to_string())
    }

    fn update_document(&self, id: PickId, handle: &str, bytes: &[u8]) -> Result<(), String> {
        let vm = JavaVM::singleton().map_err(|e| e.to_string())?;
        vm.attach_current_thread_for_scope(|env| -> jni::errors::Result<()> {
            let handle = JString::from_str(env, handle)?;
            let bytes = env.byte_array_from_slice(bytes)?;
            env.call_method(
                self.activity.as_ref(),
                jni_str!("updateDocument"),
                jni_sig!((id: jlong, handle: JString, data: [jbyte]) -> void),
                &[JValue::Long(id.0 as i64), JValue::Object(handle.as_ref()), JValue::Object(bytes.as_ref())],
            )?;
            Ok(())
        })
        .map_err(|e| e.to_string())
    }

    fn complete(&self, id: PickId, answer: Picked) {
        if let Some(pick) = lock(&self.picks).get_mut(&id) {
            pick.answer = Some(answer);
        }
        self.wake.wake();
    }
}

impl Files for AndroidFiles {
    fn pick(&self, request: PickRequest) -> PickId {
        self.start(request, None)
    }

    fn save(&self, request: PickRequest, bytes: Vec<u8>) -> PickId {
        self.start(request, Some(&bytes))
    }

    fn take_answer(&self, id: PickId) -> Option<Picked> {
        let mut picks = lock(&self.picks);
        let answer = picks.get_mut(&id)?.answer.take()?;
        picks.remove(&id);
        Some(answer)
    }

    fn forget(&self, id: PickId) {
        lock(&self.picks).remove(&id);
    }

    fn pending_pick(&self) -> Option<PendingPick> {
        lock(&self.picks)
            .iter()
            .filter(|(_, pick)| pick.answer.is_none())
            .min_by_key(|(id, _)| *id)
            .map(|(_, pick)| PendingPick { request: pick.request.clone(), sheet: false })
    }

    fn read_metadata(&self, _path: &Path) -> Result<(bool, u64), FileError> {
        Err(FileError::Unsupported)
    }
    fn read(&self, _path: &Path) -> Result<Vec<u8>, FileError> {
        Err(FileError::Unsupported)
    }
    fn write(&self, _path: &Path, _bytes: &[u8], _intent: WriteIntent) -> Result<bool, FileError> {
        Err(FileError::Unsupported)
    }
    fn last_folder(&self, _purpose: &str) -> Option<PathBuf> {
        None
    }
    fn can_pick(&self) -> bool {
        false
    }
    fn browser_saves(&self) -> bool {
        true
    }
}

const _: jni::NativeMethod = native_method! {
    java_type = ai.storyteller.wordcraft.WordCraftActivity,
    extern fn document_result(id: jlong, status: jint, text: JString, data: [jbyte]),
};
fn document_result<'local>(
    env: &mut Env<'local>,
    _activity: JObject<'local>,
    id: i64,
    status: i32,
    text: JString<'local>,
    data: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let files = lock(&FILES).upgrade();
    let Some(files) = files else { return Ok(()) };
    let id = PickId(id as u64);
    if !lock(&files.picks).contains_key(&id) {
        return Ok(());
    }
    let answer = match status {
        0 => Picked::Cancelled,
        1 => Picked::Contents(vec![(text.try_to_string(env)?, env.convert_byte_array(data)?)]),
        2 => Picked::Saved { path: PathBuf::from(text.try_to_string(env)?), file_type: None },
        _ => Picked::Failed(text.try_to_string(env)?),
    };
    files.complete(id, answer);
    Ok(())
}

const _: jni::NativeMethod = native_method! {
    java_type = ai.storyteller.wordcraft.WordCraftActivity,
    extern fn open_external_document(name: JString, contents: [jbyte]),
};
fn open_external_document<'local>(
    env: &mut Env<'local>,
    activity: JObject<'local>,
    name: JString<'local>,
    contents: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let files = lock(&FILES).upgrade();
    if let Some(files) = files
        && env.is_same_object(files.activity.as_ref(), &activity)?
    {
        files.intake.open_bytes(name.try_to_string(env)?, Arc::from(env.convert_byte_array(contents)?));
    }
    Ok(())
}
