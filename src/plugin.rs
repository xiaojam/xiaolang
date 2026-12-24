use std::sync::Arc;

use crate::gc::GcHeap;
use crate::object::Value;

#[derive(Clone)]
pub struct PluginHandle {
    pub path: String,
    #[cfg(feature = "wasm")]
    pub inner: Arc<WasmState>,
}

impl std::fmt::Debug for PluginHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PluginHandle").field("path", &self.path).finish()
    }
}

#[cfg(feature = "wasm")]
pub struct WasmState {
    pub store: std::sync::Mutex<wasmi::Store<()>>,
    pub instance: wasmi::Instance,
}

#[cfg(feature = "wasm")]
pub fn load_plugin(path: &str) -> Result<PluginHandle, String> {
    if path.trim().is_empty() {
        return Err("plugin.load(path) requires a .wasm file path or plugin repo.".to_string());
    }
    let resolved = crate::pkg::resolve_plugin_path(path);
    let bytes = std::fs::read(&resolved)
        .map_err(|e| format!("Could not read WASM plugin '{}': {}", resolved, e))?;
    let engine = wasmi::Engine::default();
    let module = wasmi::Module::new(&engine, &bytes[..])
        .map_err(|e| format!("Invalid WASM module '{}': {}", path, e))?;
    let mut store = wasmi::Store::new(&engine, ());
    let linker = <wasmi::Linker<()>>::new(&engine);
    let instance = linker
        .instantiate(&mut store, &module)
        .map_err(|e| format!("Failed instantiating WASM '{}': {}", path, e))?
        .start(&mut store)
        .map_err(|e| format!("Failed starting WASM '{}': {}", path, e))?;
    Ok(PluginHandle {
        path: path.to_string(),
        inner: Arc::new(WasmState {
            store: std::sync::Mutex::new(store),
            instance,
        }),
    })
}

#[cfg(feature = "wasm")]
pub fn call_plugin(
    handle: &PluginHandle,
    fn_name: &str,
    args: &[Value],
    _heap: &mut GcHeap,
) -> Result<Value, String> {
    use wasmi::Val;
    let mut store = handle
        .inner
        .store
        .lock()
        .map_err(|_| "Plugin lock poisoned.".to_string())?;
    let func = handle
        .inner
        .instance
        .get_func(&*store, fn_name)
        .ok_or_else(|| format!("WASM plugin '{}' has no exported function '{}'.", handle.path, fn_name))?;

    let ty = func.ty(&*store);
    if ty.params().len() != args.len() {
        return Err(format!(
            "WASM function '{}' expects {} argument(s), got {}.",
            fn_name,
            ty.params().len(),
            args.len()
        ));
    }
    let mut wasm_args = Vec::with_capacity(args.len());
    for (val, expected_ty) in args.iter().zip(ty.params().iter()) {
        let wv = match (val, expected_ty) {
            (Value::Int(i), wasmi::core::ValType::I64) => Val::I64(*i),
            (Value::Int(i), wasmi::core::ValType::I32) => Val::I32(*i as i32),
            (Value::Bool(b), wasmi::core::ValType::I32) => Val::I32(*b as i32),
            (Value::Float(f), wasmi::core::ValType::F64) => Val::F64((*f).into()),
            (Value::Float(f), wasmi::core::ValType::F32) => Val::F32((*f as f32).into()),
            (Value::Int(i), wasmi::core::ValType::F64) => Val::F64((*i as f64).into()),
            _ => {
                return Err(format!(
                    "Unsupported argument type for WASM function '{}' (supports number, decimal, yesno).",
                    fn_name
                ))
            }
        };
        wasm_args.push(wv);
    }

    let mut results = vec![Val::I64(0); ty.results().len()];
    func.call(&mut *store, &wasm_args, &mut results)
        .map_err(|e| format!("WASM execution error in '{}': {}", fn_name, e))?;

    Ok(match results.first() {
        None => Value::Null,
        Some(Val::I32(v)) => Value::Int(*v as i64),
        Some(Val::I64(v)) => Value::Int(*v),
        Some(Val::F32(v)) => Value::Float(f32::from_bits(v.to_bits()) as f64),
        Some(Val::F64(v)) => Value::Float(f64::from_bits(v.to_bits())),
        _ => Value::Null,
    })
}

#[cfg(not(feature = "wasm"))]
pub fn load_plugin(path: &str) -> Result<PluginHandle, String> {
    if path.trim().is_empty() {
        return Err("plugin.load(path) requires a .wasm file path.".to_string());
    }
    let _ = Arc::new(());
    Err("WASM plugin support is not enabled in this build. Rebuild Xiaolang with: cargo build --release --features wasm".to_string())
}

#[cfg(not(feature = "wasm"))]
pub fn call_plugin(
    _handle: &PluginHandle,
    _fn_name: &str,
    _args: &[Value],
    _heap: &mut GcHeap,
) -> Result<Value, String> {
    Err("WASM plugin support is not enabled in this build. Rebuild Xiaolang with: cargo build --release --features wasm".to_string())
}
