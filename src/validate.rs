use std::collections::HashMap;

use crate::gc::GcHeap;
use crate::object::{Obj, Value};

pub fn native_validate(heap: &mut GcHeap, args: &[Value]) -> Result<Value, String> {
    if args.len() != 2 {
        return Err("validate(data, rules) expects 2 inputs: a record of data and a record of rules.".to_string());
    }

    let data_map = match args[0] {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::Record(m)) => m.clone(),
            _ => return Err("The first input to validate(...) must be a record.".to_string()),
        },
        _ => return Err("The first input to validate(...) must be a record.".to_string()),
    };

    let rules_map = match args[1] {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::Record(m)) => m.clone(),
            _ => return Err("The second input to validate(...) must be a record of rules.".to_string()),
        },
        _ => return Err("The second input to validate(...) must be a record of rules.".to_string()),
    };

    let mut parsed_rules: HashMap<String, Vec<String>> = HashMap::new();
    for (field, rule_val) in &rules_map {
        parsed_rules.insert(field.clone(), extract_rules(heap, *rule_val)?);
    }
    let errors = validate_record_against_rules(heap, &data_map, &parsed_rules)?;

    let mut out = HashMap::new();
    out.insert("ok".to_string(), Value::Bool(errors.is_empty()));
    let err_vals: Vec<Value> = errors.into_iter().map(|e| heap.alloc_string(e)).collect();
    out.insert("errors".to_string(), heap.alloc_list(err_vals));
    Ok(heap.alloc_record(out))
}

pub fn validate_record_against_rules(
    heap: &GcHeap,
    data_map: &HashMap<String, Value>,
    rules_map: &HashMap<String, Vec<String>>,
) -> Result<Vec<String>, String> {
    let mut errors: Vec<String> = Vec::new();
    let mut fields: Vec<String> = rules_map.keys().cloned().collect();
    fields.sort();

    for field in fields {
        let rule_list = &rules_map[&field];
        let val = data_map.get(&field).copied().unwrap_or(Value::Null);

        let is_required = rule_list.iter().any(|r| r == "required");
        if matches!(val, Value::Null) {
            if is_required {
                errors.push(format!("'{}' is required.", field));
            }
            continue;
        }
        if is_required {
            if let Some(s) = get_string(heap, val) {
                if s.trim().is_empty() {
                    errors.push(format!("'{}' is required and cannot be blank.", field));
                    continue;
                }
            }
        }

        for rule in rule_list {
            if rule == "required" {
                continue;
            } else if rule == "not_empty" {
                let empty = match val {
                    Value::Null => true,
                    Value::Obj(id) => match heap.get(id) {
                        Some(Obj::String(s)) => s.is_empty(),
                        Some(Obj::List(l)) => l.is_empty(),
                        Some(Obj::Record(m)) => m.is_empty(),
                        _ => false,
                    },
                    _ => false,
                };
                if empty {
                    errors.push(format!("'{}' cannot be empty.", field));
                }
            } else if rule == "not_blank" {
                match get_string(heap, val) {
                    Some(s) if !s.trim().is_empty() => {}
                    _ => errors.push(format!("'{}' cannot be blank.", field)),
                }
            } else if rule == "text" {
                if get_string(heap, val).is_none() {
                    errors.push(format!("'{}' must be text.", field));
                }
            } else if rule == "number" {
                if !matches!(val, Value::Int(_)) {
                    errors.push(format!("'{}' must be a whole number.", field));
                }
            } else if rule == "decimal" {
                if !matches!(val, Value::Int(_) | Value::Float(_)) {
                    errors.push(format!("'{}' must be a decimal number.", field));
                }
            } else if rule == "yesno" {
                if !matches!(val, Value::Bool(_)) {
                    errors.push(format!("'{}' must be yes/no (true/false).", field));
                }
            } else if rule == "email" {
                match get_string(heap, val) {
                    Some(s) if is_valid_email(&s) => {}
                    _ => errors.push(format!("'{}' must be a valid email address.", field)),
                }
            } else if let Some(pat) = rule.strip_prefix("pattern:") {
                let re = regex::Regex::new(pat)
                    .map_err(|e| format!("ValidationError: Invalid @Pattern '{}': {}", pat, e))?;
                match get_string(heap, val) {
                    Some(s) if re.is_match(&s) => {}
                    _ => errors.push(format!("'{}' does not match required pattern '{}'.", field, pat)),
                }
            } else if let Some(n_str) = rule.strip_prefix("minimum:") {
                let min_n: f64 = n_str
                    .parse()
                    .map_err(|_| format!("Invalid minimum rule '{}' on '{}'.", rule, field))?;
                if let Some(s) = get_string(heap, val) {
                    if (s.chars().count() as f64) < min_n {
                        errors.push(format!(
                            "'{}' must be at least {} characters long.",
                            field, n_str
                        ));
                    }
                } else if let Some(Value::Obj(id)) = Some(val) {
                    if let Some(Obj::List(items)) = heap.get(id) {
                        if (items.len() as f64) < min_n {
                            errors.push(format!("'{}' must have at least {} items.", field, n_str));
                        }
                    } else {
                        errors.push(format!("'{}' does not support 'minimum' validation.", field));
                    }
                } else if let Some(num) = get_number(val) {
                    if num < min_n {
                        errors.push(format!("'{}' must be at least {}.", field, n_str));
                    }
                } else {
                    errors.push(format!("'{}' does not support 'minimum' validation.", field));
                }
            } else if let Some(n_str) = rule.strip_prefix("maximum:") {
                let max_n: f64 = n_str
                    .parse()
                    .map_err(|_| format!("Invalid maximum rule '{}' on '{}'.", rule, field))?;
                if let Some(s) = get_string(heap, val) {
                    if (s.chars().count() as f64) > max_n {
                        errors.push(format!(
                            "'{}' must be at most {} characters long.",
                            field, n_str
                        ));
                    }
                } else if let Some(Value::Obj(id)) = Some(val) {
                    if let Some(Obj::List(items)) = heap.get(id) {
                        if (items.len() as f64) > max_n {
                            errors.push(format!("'{}' must have at most {} items.", field, n_str));
                        }
                    } else {
                        errors.push(format!("'{}' does not support 'maximum' validation.", field));
                    }
                } else if let Some(num) = get_number(val) {
                    if num > max_n {
                        errors.push(format!("'{}' must be at most {}.", field, n_str));
                    }
                } else {
                    errors.push(format!("'{}' does not support 'maximum' validation.", field));
                }
            } else {
                return Err(format!("Unknown validation rule '{}' on '{}'.", rule, field));
            }
        }
    }

    Ok(errors)
}

fn extract_rules(heap: &GcHeap, val: Value) -> Result<Vec<String>, String> {
    match val {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => Ok(s
                .split('|')
                .map(|p| p.trim().to_string())
                .filter(|p| !p.is_empty())
                .collect()),
            Some(Obj::List(items)) => {
                let mut out = Vec::new();
                for it in items {
                    if let Some(s) = get_string(heap, *it) {
                        out.push(s.trim().to_string());
                    } else {
                        return Err("Validation rule list must contain text items.".to_string());
                    }
                }
                Ok(out)
            }
            _ => Err("Validation rules must be text (like \"required|email\") or a list.".to_string()),
        },
        _ => Err("Validation rules must be text or a list.".to_string()),
    }
}

fn get_string(heap: &GcHeap, val: Value) -> Option<String> {
    match val {
        Value::Obj(id) => match heap.get(id) {
            Some(Obj::String(s)) => Some(s.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn get_number(val: Value) -> Option<f64> {
    match val {
        Value::Int(i) => Some(i as f64),
        Value::Float(f) => Some(f),
        _ => None,
    }
}

fn is_valid_email(s: &str) -> bool {
    let trimmed = s.trim();
    if let Some((local, domain)) = trimmed.split_once('@') {
        !local.is_empty() && !domain.is_empty() && domain.contains('.') && !trimmed.contains(' ')
    } else {
        false
    }
}
