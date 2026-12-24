use std::collections::HashSet;
use std::fs;
use std::path::Path;

use crate::ast::{Expr, FnDecl, Stmt};
use crate::lexer::Lexer;
use crate::parser::Parser;

pub struct LintIssue {
    pub file: String,
    pub line: usize,
    pub rule: &'static str,
    pub message: String,
}

fn collect_jam_files(path: &Path, out: &mut Vec<std::path::PathBuf>) {
    if path.is_file() {
        if path.extension().and_then(|e| e.to_str()) == Some("jam") {
            out.push(path.to_path_buf());
        }
    } else if path.is_dir() {
        if let Ok(rd) = fs::read_dir(path) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.file_name().and_then(|n| n.to_str()) == Some("target") {
                    continue;
                }
                collect_jam_files(&p, out);
            }
        }
    }
}

fn collect_expr_idents(expr: &Expr, used: &mut HashSet<String>) {
    match expr {
        Expr::Ident(n, _) => {
            used.insert(n.clone());
        }
        Expr::Unary { right, .. } => collect_expr_idents(right, used),
        Expr::Binary { left, right, .. } => {
            collect_expr_idents(left, used);
            collect_expr_idents(right, used);
        }
        Expr::Assign { value, .. } => collect_expr_idents(value, used),
        Expr::Call { callee, args, .. } => {
            collect_expr_idents(callee, used);
            for a in args {
                collect_expr_idents(&a.value, used);
            }
        }
        Expr::Get { object, .. } | Expr::OptionalGet { object, .. } | Expr::TryProp { expr: object, .. } => {
            collect_expr_idents(object, used);
        }
        Expr::Is { expr, .. } => collect_expr_idents(expr, used),
        Expr::Make { args, .. } => {
            for a in args {
                collect_expr_idents(&a.value, used);
            }
        }
        Expr::FnExpr { body, .. } => {
            for s in body {
                collect_stmt_idents(s, used);
            }
        }
        Expr::List { elements, .. } => {
            for e in elements {
                collect_expr_idents(e, used);
            }
        }
        Expr::Record { entries, .. } => {
            for (_, v) in entries {
                collect_expr_idents(v, used);
            }
        }
        Expr::Index { object, index, .. } => {
            collect_expr_idents(object, used);
            collect_expr_idents(index, used);
        }
        Expr::Background { body, .. } => {
            for s in body {
                collect_stmt_idents(s, used);
            }
        }
        Expr::BackgroundFn { func, .. } => collect_expr_idents(func, used),
        Expr::WaitFor { target, .. } => collect_expr_idents(target, used),
        Expr::Match { value, arms, .. } => {
            collect_expr_idents(value, used);
            for (_, e) in arms {
                collect_expr_idents(e, used);
            }
        }
        _ => {}
    }
}

fn collect_stmt_idents(stmt: &Stmt, used: &mut HashSet<String>) {
    match stmt {
        Stmt::VarDecl { initializer: Some(e), .. } => collect_expr_idents(e, used),
        Stmt::If { cond, then_branch, else_branch, .. } => {
            collect_expr_idents(cond, used);
            for s in then_branch {
                collect_stmt_idents(s, used);
            }
            if let Some(eb) = else_branch {
                for s in eb {
                    collect_stmt_idents(s, used);
                }
            }
        }
        Stmt::While { cond, body, .. } => {
            collect_expr_idents(cond, used);
            for s in body {
                collect_stmt_idents(s, used);
            }
        }
        Stmt::ForIn { iterable, body, .. } => {
            collect_expr_idents(iterable, used);
            for s in body {
                collect_stmt_idents(s, used);
            }
        }
        Stmt::ForRange { start, end, body, .. } => {
            collect_expr_idents(start, used);
            collect_expr_idents(end, used);
            for s in body {
                collect_stmt_idents(s, used);
            }
        }
        Stmt::Return { value: Some(e), .. }
        | Stmt::Show { value: e, .. }
        | Stmt::Throw { value: e, .. }
        | Stmt::ExprStmt { expr: e, .. } => collect_expr_idents(e, used),
        Stmt::Block { stmts, .. } | Stmt::Spawn { body: stmts, .. } => {
            for s in stmts {
                collect_stmt_idents(s, used);
            }
        }
        Stmt::FnDecl(f) => {
            for s in &f.body {
                collect_stmt_idents(s, used);
            }
        }
        _ => {}
    }
}

fn check_fn(file: &str, f: &FnDecl, issues: &mut Vec<LintIssue>) {
    if f.body.len() > 60 {
        issues.push(LintIssue {
            file: file.to_string(),
            line: f.span.line,
            rule: "LONG_FUNCTION",
            message: format!("Function '{}' has {} statements (> 60); consider splitting it.", f.name, f.body.len()),
        });
    }
    let is_write_route = f
        .decorators
        .iter()
        .any(|d| matches!(d.name.as_str(), "Create" | "Post" | "Update" | "Put"));
    if is_write_route {
        let has_valid = f.decorators.iter().any(|d| d.name == "Valid")
            || f.params
                .iter()
                .any(|p| p.decorators.iter().any(|d| d.name == "Valid"));
        if !has_valid {
            issues.push(LintIssue {
                file: file.to_string(),
                line: f.span.line,
                rule: "MISSING_VALID",
                message: format!("Write route '{}' is missing @Valid validation.", f.name),
            });
        }
    }
    let mut used = HashSet::new();
    for s in &f.body {
        collect_stmt_idents(s, &mut used);
    }
    for s in &f.body {
        if let Stmt::VarDecl { name, span, .. } = s {
            if !name.starts_with('_') && !used.contains(name) {
                issues.push(LintIssue {
                    file: file.to_string(),
                    line: span.line,
                    rule: "UNUSED_VARIABLE",
                    message: format!("Variable '{}' is declared in '{}' but never used.", name, f.name),
                });
            }
        }
    }
}

pub fn lint_source(file: &str, source: &str) -> Vec<LintIssue> {
    let mut issues = Vec::new();
    let mut lexer = Lexer::new(source);
    let tokens = match lexer.tokenize() {
        Ok(t) => t,
        Err(e) => {
            issues.push(LintIssue {
                file: file.to_string(),
                line: 1,
                rule: "SYNTAX_ERROR",
                message: e,
            });
            return issues;
        }
    };
    let mut parser = Parser::new(tokens);
    let stmts = match parser.parse() {
        Ok(s) => s,
        Err(e) => {
            issues.push(LintIssue {
                file: file.to_string(),
                line: 1,
                rule: "SYNTAX_ERROR",
                message: e,
            });
            return issues;
        }
    };

    for s in &stmts {
        match s {
            Stmt::FnDecl(f) => check_fn(file, &f, &mut issues),
            Stmt::VarDecl {
                name,
                initializer: Some(Expr::String(val, _)),
                span,
                ..
            } => {
                let lower = name.to_ascii_lowercase();
                if (lower.contains("secret") || lower.contains("password") || lower.contains("apikey"))
                    && !val.is_empty()
                {
                    issues.push(LintIssue {
                        file: file.to_string(),
                        line: span.line,
                        rule: "HARDCODED_SECRET",
                        message: format!(
                            "Potential hardcoded secret in '{}'; load via settings.get(...) instead.",
                            name
                        ),
                    });
                }
            }
            _ => {}
        }
    }

    for (idx, line) in source.lines().enumerate() {
        let upper = line.to_ascii_uppercase();
        if (upper.contains("SELECT ") || upper.contains("DELETE ") || upper.contains("UPDATE "))
            && (line.contains("\" +") || line.contains("+ \"") || line.contains("${"))
        {
            issues.push(LintIssue {
                file: file.to_string(),
                line: idx + 1,
                rule: "RAW_SQL_CONCAT",
                message: "Possible string-concatenated SQL; use parameterized '?' bindings instead.".to_string(),
            });
        }
    }

    issues
}

pub fn run_lint(target: &str) -> Result<usize, String> {
    let mut files = Vec::new();
    collect_jam_files(Path::new(target), &mut files);
    if files.is_empty() {
        println!("No .jam files found in '{}'.", target);
        return Ok(0);
    }
    let mut total_issues = 0usize;
    for path in &files {
        let pstr = path.to_string_lossy().to_string();
        let src = fs::read_to_string(path).map_err(|e| format!("Could not read '{}': {}", pstr, e))?;
        let issues = lint_source(&pstr, &src);
        for iss in &issues {
            println!("{}:{}: [{}] {}", iss.file, iss.line, iss.rule, iss.message);
            total_issues += 1;
        }
    }
    println!(
        "Linted {} file(s): {} issue(s) found.",
        files.len(),
        total_issues
    );
    Ok(total_issues)
}
