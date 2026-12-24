use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

#[derive(Clone)]
pub struct QueuedMessage {
    pub id: usize,
    pub topic: String,
    pub payload: String,
    pub trace_id: Option<String>,
    pub done: bool,
}

static MQ_URL: OnceLock<Mutex<String>> = OnceLock::new();
static NEXT_MSG_ID: AtomicUsize = AtomicUsize::new(1);
static TOPICS: OnceLock<Mutex<HashMap<String, VecDeque<QueuedMessage>>>> = OnceLock::new();

fn topics() -> &'static Mutex<HashMap<String, VecDeque<QueuedMessage>>> {
    TOPICS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn connect(url: &str) -> Result<(), String> {
    let lock = MQ_URL.get_or_init(|| Mutex::new(String::new()));
    if let Ok(mut u) = lock.lock() {
        *u = url.to_string();
    }
    Ok(())
}

pub fn publish(topic: &str, payload: &str) -> Result<usize, String> {
    let id = NEXT_MSG_ID.fetch_add(1, Ordering::Relaxed);
    let mut map = topics()
        .lock()
        .map_err(|_| "Message queue lock error.".to_string())?;
    map.entry(topic.to_string())
        .or_default()
        .push_back(QueuedMessage {
            id,
            topic: topic.to_string(),
            payload: payload.to_string(),
            trace_id: crate::log::get_trace_id(),
            done: false,
        });
    Ok(id)
}

pub fn drain_pending(topic: &str) -> Vec<QueuedMessage> {
    let mut map = match topics().lock() {
        Ok(m) => m,
        Err(_) => return Vec::new(),
    };
    let mut out = Vec::new();
    if let Some(q) = map.get_mut(topic) {
        for msg in q.iter() {
            if !msg.done {
                out.push(msg.clone());
            }
        }
    }
    out
}

pub fn mark_done(topic: &str, msg_id: usize) -> Result<bool, String> {
    let mut map = topics()
        .lock()
        .map_err(|_| "Message queue lock error.".to_string())?;
    if let Some(q) = map.get_mut(topic) {
        for msg in q.iter_mut() {
            if msg.id == msg_id {
                msg.done = true;
                return Ok(true);
            }
        }
    }
    Ok(false)
}
