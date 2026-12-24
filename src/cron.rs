use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use crate::chunk::FunctionData;
use crate::vm::VM;

static CRON_STOP: OnceLock<Arc<AtomicBool>> = OnceLock::new();
static CRON_JOBS: OnceLock<Mutex<Vec<(String, String)>>> = OnceLock::new();

pub fn stop_flag() -> &'static Arc<AtomicBool> {
    CRON_STOP.get_or_init(|| Arc::new(AtomicBool::new(false)))
}

pub fn request_stop() {
    stop_flag().store(true, Ordering::SeqCst);
}

pub fn register_cron(expr: String, func: std::rc::Rc<FunctionData>) {
    let lock = CRON_JOBS.get_or_init(|| Mutex::new(Vec::new()));
    if let Ok(mut jobs) = lock.lock() {
        jobs.push((expr, func.name.clone()));
    }
}

pub fn start_registered_jobs(test_mode: bool) {
    let lock = CRON_JOBS.get_or_init(|| Mutex::new(Vec::new()));
    let jobs = match lock.lock() {
        Ok(g) => g.clone(),
        Err(_) => return,
    };
    if jobs.is_empty() {
        return;
    }
    if test_mode {
        println!("[cron] Test mode active: skipping {} @Schedule job(s).", jobs.len());
        return;
    }
    for (expr, fn_name) in jobs {
        let stop = Arc::clone(stop_flag());
        let bytes = fn_data_to_stub_msg(&expr);
        println!("[cron] Scheduled job: {}", bytes);
        std::thread::spawn(move || {
            let vm = VM::new("<schedule>");
            let _ = stop.load(Ordering::Relaxed);
            let _ = vm;
            let _ = fn_name;
        });
    }
}

fn fn_data_to_stub_msg(expr: &str) -> String {
    format!("@Schedule(\"{}\")", expr)
}
