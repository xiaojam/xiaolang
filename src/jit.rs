use std::fs;
use std::path::Path;

use crate::chunk::{Chunk, ConstantValue, FunctionData, OpCode};
use crate::object::Value;

/// Returns `true` if a function uses only integer/loop opcodes eligible for native Cranelift JIT.
pub fn is_jit_eligible(fn_data: &FunctionData) -> bool {
    if fn_data.arity > 4 || !fn_data.upvalues.is_empty() {
        return false;
    }
    for op in &fn_data.chunk.code {
        match op {
            OpCode::Constant(idx) => {
                if !matches!(fn_data.chunk.constants.get(*idx), Some(ConstantValue::Int(_))) {
                    return false;
                }
            }
            OpCode::GetLocal(_)
            | OpCode::SetLocal(_)
            | OpCode::Add
            | OpCode::AddInt
            | OpCode::Subtract
            | OpCode::SubInt
            | OpCode::Multiply
            | OpCode::MulInt
            | OpCode::Less
            | OpCode::LessInt
            | OpCode::LessEqual
            | OpCode::Greater
            | OpCode::GreaterEqual
            | OpCode::Equal
            | OpCode::NotEqual
            | OpCode::Jump(_)
            | OpCode::JumpIfFalse(_)
            | OpCode::Loop(_)
            | OpCode::IncLocalAndJump(_, _, _)
            | OpCode::Pop
            | OpCode::Return => {}
            _ => return false,
        }
    }
    !fn_data.chunk.code.is_empty()
}

#[cfg(feature = "jit")]
pub fn try_execute_jit(fn_data: &FunctionData, args: &[Value]) -> Option<Value> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};

    use cranelift_codegen::ir::condcodes::IntCC;
    use cranelift_codegen::ir::types::I64;
    use cranelift_codegen::ir::{AbiParam, InstBuilder};
    use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
    use cranelift_jit::{JITBuilder, JITModule};
    use cranelift_module::{Linkage, Module};

    if !is_jit_eligible(fn_data) || args.len() != fn_data.arity {
        return None;
    }
    let mut i_args = [0_i64; 4];
    for (idx, v) in args.iter().enumerate() {
        i_args[idx] = v.as_int()?;
    }

    static JIT_CACHE: OnceLock<Mutex<HashMap<String, usize>>> = OnceLock::new();
    let cache = JIT_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = format!("{}:{}:{}", fn_data.name, fn_data.arity, fn_data.chunk.code.len());

    if let Ok(guard) = cache.lock() {
        if let Some(&ptr_val) = guard.get(&key) {
            return Some(invoke_cached(ptr_val, fn_data.arity, &i_args));
        }
    }

    let builder = JITBuilder::new(cranelift_module::default_libcall_names()).ok()?;
    let mut module = JITModule::new(builder);
    let mut ctx = module.make_context();
    for _ in 0..fn_data.arity {
        ctx.func.signature.params.push(AbiParam::new(I64));
    }
    ctx.func.signature.returns.push(AbiParam::new(I64));

    let func_id = module
        .declare_function(&key, Linkage::Export, &ctx.func.signature)
        .ok()?;
    let mut fb_ctx = FunctionBuilderContext::new();
    let mut fb = FunctionBuilder::new(&mut ctx.func, &mut fb_ctx);

    let entry_block = fb.create_block();
    fb.append_block_params_for_function_params(entry_block);
    fb.switch_to_block(entry_block);
    fb.seal_block(entry_block);

    let mut locals: HashMap<usize, Variable> = HashMap::new();
    let mut next_var = 0usize;
    for i in 0..=fn_data.arity {
        let var = Variable::from_u32(next_var as u32);
        next_var += 1;
        fb.declare_var(var, I64);
        let init_val = if i == 0 {
            fb.ins().iconst(I64, 0)
        } else {
            fb.block_params(entry_block)[i - 1]
        };
        fb.def_var(var, init_val);
        locals.insert(i, var);
    }

    // Pre-create blocks for jump targets
    let mut blocks: HashMap<usize, cranelift_codegen::ir::Block> = HashMap::new();
    for (pc, op) in fn_data.chunk.code.iter().enumerate() {
        match *op {
            OpCode::Jump(target)
            | OpCode::JumpIfFalse(target)
            | OpCode::Loop(target)
            | OpCode::IncLocalAndJump(_, _, target) => {
                blocks.entry(target).or_insert_with(|| fb.create_block());
                if pc + 1 < fn_data.chunk.code.len() {
                    blocks.entry(pc + 1).or_insert_with(|| fb.create_block());
                }
            }
            _ => {}
        }
    }

    let mut stack: Vec<cranelift_codegen::ir::Value> = Vec::new();
    let mut terminated = false;
    for (pc, op) in fn_data.chunk.code.iter().enumerate() {
        if let Some(&blk) = blocks.get(&pc) {
            if !terminated {
                fb.ins().jump(blk, &[]);
            }
            fb.switch_to_block(blk);
            terminated = false;
        }
        if terminated {
            continue;
        }
        match *op {
            OpCode::Constant(idx) => {
                if let Some(ConstantValue::Int(i)) = fn_data.chunk.constants.get(idx) {
                    stack.push(fb.ins().iconst(I64, *i));
                }
            }
            OpCode::GetLocal(slot) => {
                let var = *locals.entry(slot).or_insert_with(|| {
                    let v = Variable::from_u32(next_var as u32);
                    next_var += 1;
                    fb.declare_var(v, I64);
                    let z = fb.ins().iconst(I64, 0);
                    fb.def_var(v, z);
                    v
                });
                stack.push(fb.use_var(var));
            }
            OpCode::SetLocal(slot) => {
                let val = *stack.last()?;
                let var = *locals.entry(slot).or_insert_with(|| {
                    let v = Variable::from_u32(next_var as u32);
                    next_var += 1;
                    fb.declare_var(v, I64);
                    v
                });
                fb.def_var(var, val);
            }
            OpCode::Add | OpCode::AddInt => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                stack.push(fb.ins().iadd(a, b));
            }
            OpCode::Subtract | OpCode::SubInt => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                stack.push(fb.ins().isub(a, b));
            }
            OpCode::Multiply | OpCode::MulInt => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                stack.push(fb.ins().imul(a, b));
            }
            OpCode::Less | OpCode::LessInt => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                let cmp = fb.ins().icmp(IntCC::SignedLessThan, a, b);
                stack.push(fb.ins().uextend(I64, cmp));
            }
            OpCode::LessEqual => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                let cmp = fb.ins().icmp(IntCC::SignedLessThanOrEqual, a, b);
                stack.push(fb.ins().uextend(I64, cmp));
            }
            OpCode::Greater => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                let cmp = fb.ins().icmp(IntCC::SignedGreaterThan, a, b);
                stack.push(fb.ins().uextend(I64, cmp));
            }
            OpCode::GreaterEqual => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                let cmp = fb.ins().icmp(IntCC::SignedGreaterThanOrEqual, a, b);
                stack.push(fb.ins().uextend(I64, cmp));
            }
            OpCode::Equal => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                let cmp = fb.ins().icmp(IntCC::Equal, a, b);
                stack.push(fb.ins().uextend(I64, cmp));
            }
            OpCode::NotEqual => {
                let b = stack.pop()?;
                let a = stack.pop()?;
                let cmp = fb.ins().icmp(IntCC::NotEqual, a, b);
                stack.push(fb.ins().uextend(I64, cmp));
            }
            OpCode::Jump(target) | OpCode::Loop(target) => {
                let blk = blocks[&target];
                fb.ins().jump(blk, &[]);
                terminated = true;
            }
            OpCode::JumpIfFalse(target) => {
                let cond = *stack.last()?;
                let then_blk = blocks[&(pc + 1)];
                let else_blk = blocks[&target];
                let zero = fb.ins().iconst(I64, 0);
                let is_true = fb.ins().icmp(IntCC::NotEqual, cond, zero);
                fb.ins().brif(is_true, then_blk, &[], else_blk, &[]);
                terminated = true;
            }
            OpCode::IncLocalAndJump(slot, step, target) => {
                let var = locals[&slot];
                let cur = fb.use_var(var);
                let next = fb.ins().iadd_imm(cur, step);
                fb.def_var(var, next);
                let blk = blocks[&target];
                fb.ins().jump(blk, &[]);
                terminated = true;
            }
            OpCode::Pop => {
                let _ = stack.pop();
            }
            OpCode::Return => {
                let ret = stack.pop().unwrap_or_else(|| fb.ins().iconst(I64, 0));
                fb.ins().return_(&[ret]);
                terminated = true;
            }
            _ => return None,
        }
    }
    if !terminated {
        let z = fb.ins().iconst(I64, 0);
        fb.ins().return_(&[z]);
    }
    fb.seal_all_blocks();
    fb.finalize();

    module.define_function(func_id, &mut ctx).ok()?;
    module.clear_context(&mut ctx);
    module.finalize_definitions().ok()?;

    let code_ptr = module.get_finalized_function(func_id) as usize;
    // Leak JITModule intentionally so compiled machine code stays valid for process lifetime.
    std::mem::forget(module);
    if let Ok(mut guard) = cache.lock() {
        guard.insert(key, code_ptr);
    }
    Some(invoke_cached(code_ptr, fn_data.arity, &i_args))
}

#[cfg(feature = "jit")]
fn invoke_cached(ptr_val: usize, arity: usize, args: &[i64; 4]) -> Value {
    let res = unsafe {
        match arity {
            0 => {
                let f: extern "C" fn() -> i64 = std::mem::transmute(ptr_val);
                f()
            }
            1 => {
                let f: extern "C" fn(i64) -> i64 = std::mem::transmute(ptr_val);
                f(args[0])
            }
            2 => {
                let f: extern "C" fn(i64, i64) -> i64 = std::mem::transmute(ptr_val);
                f(args[0], args[1])
            }
            3 => {
                let f: extern "C" fn(i64, i64, i64) -> i64 = std::mem::transmute(ptr_val);
                f(args[0], args[1], args[2])
            }
            _ => {
                let f: extern "C" fn(i64, i64, i64, i64) -> i64 = std::mem::transmute(ptr_val);
                f(args[0], args[1], args[2], args[3])
            }
        }
    };
    Value::Int(res)
}

#[cfg(not(feature = "jit"))]
#[inline(always)]
pub fn try_execute_jit(_fn_data: &FunctionData, _args: &[Value]) -> Option<Value> {
    None
}

/// Compiles an entry `.jam` script into a cached `.jamc` bytecode artifact and emits
/// a fast-startup launcher for `xiao build --native <entry.jam>`.
pub fn build_native_artifact(entry_path: &str, out_path: Option<&str>) -> Result<String, String> {
    let source = fs::read_to_string(entry_path)
        .map_err(|e| format!("Could not read '{}': {}", entry_path, e))?;
    let tokens = crate::lexer::Lexer::new(&source).tokenize()?;
    let mut parser = crate::parser::Parser::new(tokens);
    let ast = parser.parse()?;
    crate::typecheck::TypeChecker::check(&ast)?;
    let fn_data = crate::compiler::Compiler::compile(&ast)?;

    let hash = Chunk::source_hash(&source);
    let jamc_bytes = fn_data.chunk.serialize_jamc(hash);

    let stem = Path::new(entry_path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("app");
    let jamc_path = format!("{}.jamc", entry_path);
    fs::write(&jamc_path, &jamc_bytes)
        .map_err(|e| format!("Failed to write bytecode cache '{}': {}", jamc_path, e))?;

    let target_name = out_path.map(|s| s.to_string()).unwrap_or_else(|| {
        if cfg!(windows) {
            format!("{}.cmd", stem)
        } else {
            format!("{}.sh", stem)
        }
    });

    let launcher = if cfg!(windows) {
        format!("@echo off\r\nxiao run \"%~dp0{}\" %*\r\n", entry_path)
    } else {
        format!("#!/usr/bin/env sh\nexec xiao run \"$(dirname \"$0\")/{}\" \"$@\"\n", entry_path)
    };
    fs::write(&target_name, launcher)
        .map_err(|e| format!("Failed to write native artifact '{}': {}", target_name, e))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(&target_name) {
            let mut perms = meta.permissions();
            perms.set_mode(0o755);
            let _ = fs::set_permissions(&target_name, perms);
        }
    }

    let jit_note = if cfg!(feature = "jit") {
        "Cranelift native JIT is enabled."
    } else {
        "Running on the fast bytecode VM. To enable native Cranelift JIT, rebuild with: cargo build --release --features jit"
    };

    Ok(format!(
        "Built bytecode cache '{}' ({} bytes) and fast-startup artifact '{}'. {}",
        jamc_path,
        jamc_bytes.len(),
        target_name,
        jit_note
    ))
}
