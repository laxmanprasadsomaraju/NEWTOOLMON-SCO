//! Answers a long load remembers from row to row, so half a million of them don't ask the same question again.
//! Outside such a load nothing is remembered and every question goes to the database.
use crate::error::Result;
use std::{any::Any, collections::HashMap, sync::{Arc, Mutex}};
use uuid::Uuid;

type Known = HashMap<String, Arc<dyn Any + Send + Sync>>;
#[derive(Clone, Default)]
pub struct Memo { known: Arc<Mutex<Known>>, /** The id the next record written gets, see [`next_id`]. */ next: Arc<Mutex<Option<Uuid>>> }
tokio::task_local! { static MEMO: Memo; }
/// More distinct answers than this and they are forgotten, so memory stays level.
const MOST: usize = 200_000;

pub async fn remembering<T>(m: Memo, f: impl Future<Output = T>) -> T { MEMO.scope(m, f).await }
pub fn active() -> bool { MEMO.try_with(|_| ()).is_ok() }
pub fn get<T: Clone + 'static>(key: impl FnOnce() -> String) -> Option<T> { MEMO.try_with(|m| m.known.lock().ok()?.get(&key())?.downcast_ref::<T>().cloned()).ok().flatten() }
pub fn put<T: Send + Sync + 'static>(key: impl FnOnce() -> String, v: T) { let _ = MEMO.try_with(|m| if let Ok(mut k) = m.known.lock() { if k.len() >= MOST { k.clear(); } k.insert(key(), Arc::new(v)); }); }
/// The answer of `f`, asked once per key. Errors are not remembered.
pub async fn once<T: Clone + Send + Sync + 'static>(key: impl Fn() -> String, f: impl Future<Output = Result<T>>) -> Result<T> {
    if !active() { return f.await; }
    if let Some(v) = get::<T>(&key) { return Ok(v); }
    let v = f.await?; put(&key, v.clone()); Ok(v)
}
pub fn forget(m: &Memo) { if let Ok(mut k) = m.known.lock() { k.clear(); } }

/// Records of a load carry ids counted up from its own start, by which undoing it finds them.
pub fn give_id(id: Uuid) { let _ = MEMO.try_with(|m| if let Ok(mut n) = m.next.lock() { *n = Some(id); }); }
pub fn next_id() -> Option<Uuid> { MEMO.try_with(|m| m.next.lock().ok().and_then(|mut n| n.take())).ok().flatten() }
