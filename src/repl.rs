use std::io::{self, Write};

use crate::compiler::Compiler;
use crate::lexer::Lexer;
use crate::parser::Parser;
use crate::typecheck::TypeChecker;
use crate::vm::VM;

pub fn run_repl() {
    println!("Xiaolang Interactive REPL (type 'exit' to quit)");
    let mut vm = VM::new("<repl>");
    let stdin = io::stdin();

    loop {
        print!("xiao> ");
        let _ = io::stdout().flush();
        let mut line = String::new();
        if stdin.read_line(&mut line).unwrap_or(0) == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "exit" || trimmed == "quit" {
            break;
        }

        let mut lexer = Lexer::new(trimmed);
        let tokens = match lexer.tokenize() {
            Ok(t) => t,
            Err(e) => {
                eprintln!("{}", e);
                continue;
            }
        };
        let mut parser = Parser::new(tokens);
        let ast = match parser.parse() {
            Ok(a) => a,
            Err(e) => {
                eprintln!("{}", e);
                continue;
            }
        };
        if let Err(e) = TypeChecker::check(&ast) {
            eprintln!("{}", e);
            continue;
        }
        match Compiler::compile(&ast) {
            Ok(func) => {
                if let Err(e) = vm.interpret(func) {
                    eprintln!("{}", e);
                }
            }
            Err(e) => eprintln!("{}", e),
        }
    }
}
