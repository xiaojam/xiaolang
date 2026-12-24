use crate::ast::{
    AssignTarget, BinaryOp, CallArg, CatchClause, Decorator, Expr, FnDecl, InterfaceMethodSig,
    MatchArm, MatchPattern, Param, Stmt, TypeAnnotation, UnaryOp, Visibility,
};
use crate::token::{Span, Token, TokenKind};

pub struct Parser {
    tokens: Vec<Token>,
    current: usize,
}

impl Parser {
    pub fn new(tokens: Vec<Token>) -> Self {
        Self { tokens, current: 0 }
    }

    pub fn parse(&mut self) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        while !self.is_at_end() {
            stmts.push(self.parse_declaration()?);
        }
        Ok(stmts)
    }

    fn parse_declaration(&mut self) -> Result<Stmt, String> {
        let mut decorators = Vec::new();
        while self.match_kind(&TokenKind::At) {
            decorators.push(self.parse_decorator()?);
        }

        if !decorators.is_empty() {
            return match self.peek().kind {
                TokenKind::Function => Ok(Stmt::FnDecl(self.parse_fn_decl(decorators)?)),
                TokenKind::Class => self.parse_class_decl(false, decorators),
                TokenKind::Dto => self.parse_dto_decl(decorators),
                TokenKind::Abstract => {
                    self.advance();
                    self.parse_class_decl(true, decorators)
                }
                _ => Err(self.error_here(
                    "Decorators like @Get or @Data can only be placed right above a 'function' or 'class' declaration.",
                )),
            };
        }

        if let TokenKind::Identifier(ref word) = self.peek().kind {
            if let Some(hint) = teacher_keyword_hint(word) {
                return Err(self.error_here(hint));
            }
        }

        match self.peek().kind {
            TokenKind::Import => self.parse_import(),
            TokenKind::Export => self.parse_export(),
            TokenKind::Set => self.parse_var_decl(false),
            TokenKind::Fixed => self.parse_var_decl(true),
            TokenKind::Function => Ok(Stmt::FnDecl(self.parse_fn_decl(Vec::new())?)),
            TokenKind::Interface => self.parse_interface_decl(),
            TokenKind::Enum => self.parse_enum_decl(),
            TokenKind::Abstract => {
                self.advance();
                self.parse_class_decl(true, Vec::new())
            }
            TokenKind::Class => self.parse_class_decl(false, Vec::new()),
            TokenKind::Dto => self.parse_dto_decl(Vec::new()),
            TokenKind::Repository => self.parse_repository_decl(),
            TokenKind::Mapper => self.parse_mapper_decl(),
            TokenKind::Alias => self.parse_alias_decl(),
            TokenKind::Extend => self.parse_extend_decl(),
            _ => self.parse_statement(),
        }
    }

    fn parse_export(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let inner = match self.peek().kind {
            TokenKind::Set => self.parse_var_decl(false)?,
            TokenKind::Fixed => self.parse_var_decl(true)?,
            TokenKind::Function => Stmt::FnDecl(self.parse_fn_decl(Vec::new())?),
            TokenKind::Interface => self.parse_interface_decl()?,
            TokenKind::Enum => self.parse_enum_decl()?,
            TokenKind::Abstract => {
                self.advance();
                self.parse_class_decl(true, Vec::new())?
            }
            TokenKind::Class => self.parse_class_decl(false, Vec::new())?,
            _ => {
                return Err(self.error_at(
                    span,
                    "'export' can only be used before 'set', 'fixed', 'function', 'interface', 'enum', or 'class'.",
                ))
            }
        };
        Ok(Stmt::Export {
            stmt: Box::new(inner),
            span,
        })
    }

    fn parse_enum_decl(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let name = self.consume_ident("Please give a name to your enum (example: enum Role { Admin, Member }).")?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' after the enum name.")?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let v = self.consume_ident("Expected an enum choice name inside '{ ... }'.")?;
            variants.push(v);
            self.match_kind(&TokenKind::Comma);
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close the enum.")?;
        Ok(Stmt::Enum {
            name,
            variants,
            span,
        })
    }

    fn parse_import(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        self.consume(&TokenKind::LeftBrace, "I expected '{' after 'import' (example: import { User } from \"./user.jam\").")?;
        let mut names = Vec::new();
        if !self.check(&TokenKind::RightBrace) {
            loop {
                names.push(self.consume_ident("Expected name to import.")?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' after the imported names.")?;
        self.consume(&TokenKind::From, "I expected 'from' followed by the file path.")?;
        let path = match self.peek().kind.clone() {
            TokenKind::String(s) => {
                self.advance();
                s
            }
            _ => return Err(self.error_here("I expected a quoted file path after 'from', like \"./user.jam\".")),
        };
        self.optional_semicolon();
        Ok(Stmt::Import { names, path, span })
    }

    fn parse_decorator(&mut self) -> Result<Decorator, String> {
        let span = self.previous().span;
        let name = self.consume_ident("Expected decorator name after '@', like @Get or @Schedule.")?;
        let mut args = Vec::new();
        if self.match_kind(&TokenKind::LeftParen) {
            if !self.check(&TokenKind::RightParen) {
                loop {
                    args.push(self.parse_expression()?);
                    if !self.match_kind(&TokenKind::Comma) {
                        break;
                    }
                }
            }
            self.consume(&TokenKind::RightParen, "I expected ')' after decorator inputs.")?;
        }
        Ok(Decorator { name, args, span })
    }

    fn parse_type_params(&mut self) -> Result<Vec<String>, String> {
        let mut params = Vec::new();
        if self.match_kind(&TokenKind::Less) {
            loop {
                params.push(self.consume_ident("Expected type parameter name inside '<...>'.")?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
            self.consume(&TokenKind::Greater, "I expected '>' to close the type parameters.")?;
        }
        Ok(params)
    }

    fn parse_type_annotation(&mut self) -> Result<Option<TypeAnnotation>, String> {
        if !self.match_kind(&TokenKind::Colon) {
            return Ok(None);
        }
        Ok(Some(self.parse_type_expr()?))
    }

    fn parse_type_expr(&mut self) -> Result<TypeAnnotation, String> {
        let name = self.consume_ident("Expected a type name after ':', such as number, decimal, text, yesno, list, or record.")?;
        let mut type_args = Vec::new();
        if name == "anyOf" && self.match_kind(&TokenKind::LeftParen) {
            loop {
                type_args.push(self.parse_type_expr()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
            self.consume(&TokenKind::RightParen, "I expected ')' to close anyOf(...).")?;
        } else if self.match_kind(&TokenKind::Less) {
            loop {
                type_args.push(self.parse_type_expr()?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
            self.consume(&TokenKind::Greater, "I expected '>' after type arguments.")?;
        }
        let nullable = self.match_kind(&TokenKind::Question);
        Ok(TypeAnnotation {
            name,
            nullable,
            type_args,
        })
    }

    fn parse_var_decl(&mut self, is_const: bool) -> Result<Stmt, String> {
        let kw = self.advance().clone();
        if self.match_kind(&TokenKind::LeftBrace) {
            let mut names = Vec::new();
            while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
                names.push(self.consume_ident("Expected field name inside '{ ... }'.")?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
            self.consume(&TokenKind::RightBrace, "I expected '}' after record destructuring.")?;
            self.consume(&TokenKind::Equal, "I expected '=' after destructuring pattern.")?;
            let initializer = self.parse_expression()?;
            self.optional_semicolon();
            return Ok(Stmt::DestructureRecord {
                names,
                is_const,
                initializer,
                span: kw.span,
            });
        }

        if self.match_kind(&TokenKind::LeftBracket) {
            let mut names = Vec::new();
            while !self.check(&TokenKind::RightBracket) && !self.is_at_end() {
                names.push(self.consume_ident("Expected item name inside '[ ... ]'.")?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
            self.consume(&TokenKind::RightBracket, "I expected ']' after list destructuring.")?;
            self.consume(&TokenKind::Equal, "I expected '=' after destructuring pattern.")?;
            let initializer = self.parse_expression()?;
            self.optional_semicolon();
            return Ok(Stmt::DestructureList {
                names,
                is_const,
                initializer,
                span: kw.span,
            });
        }

        let name = self.consume_ident("Please give a name for this variable.")?;
        let type_ann = self.parse_type_annotation()?;
        let initializer = if self.match_kind(&TokenKind::Equal) {
            Some(self.parse_expression()?)
        } else if is_const {
            return Err(self.error_here("A 'fixed' constant must be given an initial value with '='."));
        } else {
            None
        };
        self.optional_semicolon();
        Ok(Stmt::VarDecl {
            name,
            is_const,
            type_ann,
            initializer,
            span: kw.span,
        })
    }

    fn parse_fn_decl(&mut self, decorators: Vec<Decorator>) -> Result<FnDecl, String> {
        let fn_tok = self.consume(&TokenKind::Function, "I expected 'function'.")?.clone();
        let name = self.consume_ident("Please give a name to your function.")?;
        let type_params = self.parse_type_params()?;
        let (params, return_type, body) = self.parse_fn_params_and_body()?;
        Ok(FnDecl {
            name,
            type_params,
            params,
            return_type,
            body,
            decorators,
            span: fn_tok.span,
        })
    }

    fn parse_param_list(&mut self) -> Result<Vec<Param>, String> {
        self.consume(&TokenKind::LeftParen, "I expected '(' before parameter list.")?;
        let mut params = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                let mut p_decs = Vec::new();
                while self.match_kind(&TokenKind::At) {
                    p_decs.push(self.parse_decorator()?);
                }
                let is_variadic = self.match_kind(&TokenKind::Many);
                let name = self.consume_ident("Expected parameter name.")?;
                let type_ann = self.parse_type_annotation()?;
                let default_value = if self.match_kind(&TokenKind::Equal) {
                    Some(self.parse_expression()?)
                } else {
                    None
                };
                params.push(Param {
                    name,
                    is_variadic,
                    type_ann,
                    default_value,
                    decorators: p_decs,
                });
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::RightParen, "I expected ')' after parameters.")?;
        Ok(params)
    }

    fn parse_fn_params_and_body(
        &mut self,
    ) -> Result<(Vec<Param>, Option<TypeAnnotation>, Vec<Stmt>), String> {
        let params = self.parse_param_list()?;
        let return_type = if self.match_kind(&TokenKind::Arrow) {
            Some(self.parse_type_expr()?)
        } else {
            self.parse_type_annotation()?
        };
        self.consume(&TokenKind::LeftBrace, "I expected '{' to start the function body.")?;
        let body = self.parse_block_stmts()?;
        Ok((params, return_type, body))
    }

    fn parse_alias_decl(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let name = self.consume_ident("Please give a name to your type alias (example: alias UserId = text).")?;
        self.consume(&TokenKind::Equal, "I expected '=' after alias name.")?;
        let target = self.parse_type_expr()?;
        self.optional_semicolon();
        Ok(Stmt::TypeAlias { name, target, span })
    }

    fn parse_extend_decl(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let target_type = self.consume_ident("Please specify which type to extend (example: extend text { ... }).")?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' after the type name in 'extend'.")?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let mut decs = Vec::new();
            while self.match_kind(&TokenKind::At) {
                decs.push(self.parse_decorator()?);
            }
            methods.push(self.parse_fn_decl(decs)?);
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close the 'extend' block.")?;
        Ok(Stmt::Extend {
            target_type,
            methods,
            span,
        })
    }

    fn parse_interface_decl(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let name = self.consume_ident("Please give a name to your interface.")?;
        let type_params = self.parse_type_params()?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' after the interface name.")?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let _ = self.match_kind(&TokenKind::Function);
            let mname = self.consume_ident("Expected method name in interface.")?;
            let params = self.parse_param_list()?;
            let return_type = self.parse_type_annotation()?;
            self.optional_semicolon();
            methods.push(InterfaceMethodSig {
                name: mname,
                params,
                return_type,
            });
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close the interface.")?;
        Ok(Stmt::InterfaceDecl {
            name,
            type_params,
            methods,
            span,
        })
    }

    fn parse_class_decl(&mut self, is_abstract: bool, decorators: Vec<Decorator>) -> Result<Stmt, String> {
        let cls_tok = self.consume(&TokenKind::Class, "I expected 'class'.")?.clone();
        let name = self.consume_ident("Please give a name to your class.")?;
        let type_params = self.parse_type_params()?;
        let superclass = if self.match_kind(&TokenKind::Extends) {
            Some(self.consume_ident("Expected parent class name after 'extends'.")?)
        } else {
            None
        };
        let mut implements = Vec::new();
        if self.match_kind(&TokenKind::Implements) {
            loop {
                implements.push(self.consume_ident("Expected interface name after 'implements'.")?);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::LeftBrace, "I expected '{' to start the class body.")?;

        let has_data = decorators.iter().any(|d| d.name == "Data");
        let has_getter = has_data || decorators.iter().any(|d| d.name == "Getter");
        let has_setter = has_data || decorators.iter().any(|d| d.name == "Setter");
        let has_constructor = has_data || decorators.iter().any(|d| d.name == "Constructor");
        let has_empty_constructor = decorators.iter().any(|d| d.name == "EmptyConstructor");
        let has_immutable = decorators.iter().any(|d| d.name == "Immutable");
        let has_soft_delete = decorators.iter().any(|d| d.name == "SoftDelete");
        let has_audited = decorators.iter().any(|d| d.name == "Audited");
        let table_override = decorators
            .iter()
            .find(|d| d.name == "Table")
            .and_then(|d| d.args.first())
            .and_then(|e| match e {
                Expr::String(s, _) => Some(s.clone()),
                _ => None,
            });
        let is_entity = has_soft_delete
            || has_audited
            || table_override.is_some()
            || decorators.iter().any(|d| d.name == "Entity");

        let mut fields = Vec::new();
        let mut field_validations: Vec<(String, Vec<String>)> = Vec::new();
        let mut entity_fields: Vec<crate::object::EntityFieldMeta> = Vec::new();
        let mut entity_relations: Vec<crate::object::EntityRelationMeta> = Vec::new();
        let mut json_meta = crate::object::JsonClassMeta::default();
        if let Some(st) = decorators
            .iter()
            .find(|d| d.name == "JsonStyle")
            .and_then(|d| d.args.first())
            .and_then(|e| match e {
                Expr::String(s, _) => Some(s.clone()),
                _ => None,
            })
        {
            json_meta.style = Some(st);
        }
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let mut m_decs = Vec::new();
            while self.match_kind(&TokenKind::At) {
                m_decs.push(self.parse_decorator()?);
            }
            let vis = if self.match_kind(&TokenKind::Private) {
                Visibility::Private
            } else if self.match_kind(&TokenKind::Protected) {
                Visibility::Protected
            } else {
                let _ = self.match_kind(&TokenKind::Public);
                Visibility::Public
            };
            let is_static = self.match_kind(&TokenKind::Static);
            let is_override = self.match_kind(&TokenKind::Override);

            let is_set = self.match_kind(&TokenKind::Set);
            let mut is_fixed = if !is_set {
                self.match_kind(&TokenKind::Fixed)
            } else {
                false
            };

            if is_set || is_fixed {
                if has_immutable {
                    is_fixed = true;
                }
                let field_name = self.consume_ident("Expected field name.")?;
                let field_ty = self.parse_type_annotation()?;
                let default_val = if self.match_kind(&TokenKind::Equal) {
                    Some(self.parse_expression()?)
                } else {
                    None
                };
                self.optional_semicolon();
                let mut rules = Vec::new();
                let mut col_name = to_snake_case(&field_name);
                let mut is_id = false;
                let mut is_auto_inc = false;
                let mut is_generated_uuid = false;
                let mut is_unique = false;
                let mut is_index = false;
                let mut is_created_at = false;
                let mut is_updated_at = false;
                let mut creatable = true;
                let mut updatable = true;
                let mut nullable = true;
                let mut is_relation_only = false;

                for fdec in &m_decs {
                    match fdec.name.as_str() {
                        "Id" => is_id = true,
                        "AutoIncrement" => is_auto_inc = true,
                        "GeneratedUuid" => is_generated_uuid = true,
                        "Unique" => is_unique = true,
                        "Index" => is_index = true,
                        "CreatedAt" => is_created_at = true,
                        "UpdatedAt" => is_updated_at = true,
                        "JsonIgnore" => json_meta.ignore.push(field_name.clone()),
                        "JsonName" => {
                            if let Some(Expr::String(jn, _)) = fdec.args.first() {
                                json_meta.names.insert(field_name.clone(), jn.clone());
                            }
                        }
                        "DateFormat" => {
                            if let Some(Expr::String(df, _)) = fdec.args.first() {
                                json_meta.date_formats.insert(field_name.clone(), df.clone());
                            }
                        }
                        "Column" => match fdec.args.first() {
                            Some(Expr::String(c, _)) => col_name = c.clone(),
                            Some(Expr::Record { entries, .. }) => {
                                for (k, v) in entries {
                                    match (k.as_str(), v) {
                                        ("name", Expr::String(s, _)) => col_name = s.clone(),
                                        ("creatable", Expr::Bool(b, _)) => creatable = *b,
                                        ("updatable", Expr::Bool(b, _)) => updatable = *b,
                                        ("nullable", Expr::Bool(b, _)) => nullable = *b,
                                        _ => {}
                                    }
                                }
                            }
                            _ => {
                                return Err(format!(
                                    "On line {}: @Column expects a name string or options record like @Column({{ name: \"email\", updatable: false }}).",
                                    fdec.span.line
                                ));
                            }
                        },
                        "BelongsTo" | "ManyToMany" => {
                            let target = match fdec.args.first() {
                                Some(Expr::Ident(t, _)) | Some(Expr::String(t, _)) => t.clone(),
                                _ => {
                                    return Err(format!(
                                        "On line {}: @{} expects TargetEntity and key/table name.",
                                        fdec.span.line, fdec.name
                                    ))
                                }
                            };
                            let key_or_table = match fdec.args.get(1) {
                                Some(Expr::String(k, _)) | Some(Expr::Ident(k, _)) => k.clone(),
                                _ => format!("{}_id", target.to_lowercase()),
                            };
                            if fdec.name == "ManyToMany" {
                                is_relation_only = true;
                            }
                            entity_relations.push(crate::object::EntityRelationMeta {
                                kind: fdec.name.clone(),
                                field_name: field_name.clone(),
                                target_entity: target,
                                key_or_table,
                            });
                        }
                        "HasOne" | "HasMany" => {
                            let target = match fdec.args.first() {
                                Some(Expr::Ident(t, _)) | Some(Expr::String(t, _)) => t.clone(),
                                _ => {
                                    return Err(format!(
                                        "On line {}: @{} expects TargetEntity.",
                                        fdec.span.line, fdec.name
                                    ))
                                }
                            };
                            is_relation_only = true;
                            entity_relations.push(crate::object::EntityRelationMeta {
                                kind: fdec.name.clone(),
                                field_name: field_name.clone(),
                                target_entity: target,
                                key_or_table: String::new(),
                            });
                        }
                        "Required" => rules.push("required".to_string()),
                        "NotEmpty" => rules.push("not_empty".to_string()),
                        "NotBlank" => rules.push("not_blank".to_string()),
                        "Email" => rules.push("email".to_string()),
                        "Min" => {
                            let val = fdec.args.first().ok_or_else(|| {
                                format!("On line {}: @Min(n) needs 1 number.", fdec.span.line)
                            })?;
                            rules.push(format!("minimum:{}", expr_to_rule_num(val, fdec.span.line)?));
                        }
                        "Max" => {
                            let val = fdec.args.first().ok_or_else(|| {
                                format!("On line {}: @Max(n) needs 1 number.", fdec.span.line)
                            })?;
                            rules.push(format!("maximum:{}", expr_to_rule_num(val, fdec.span.line)?));
                        }
                        "Size" => {
                            if fdec.args.len() != 2 {
                                return Err(format!(
                                    "On line {}: @Size(min, max) needs 2 numbers.",
                                    fdec.span.line
                                ));
                            }
                            rules.push(format!(
                                "minimum:{}",
                                expr_to_rule_num(&fdec.args[0], fdec.span.line)?
                            ));
                            rules.push(format!(
                                "maximum:{}",
                                expr_to_rule_num(&fdec.args[1], fdec.span.line)?
                            ));
                        }
                        "Pattern" => {
                            let pat = match fdec.args.first() {
                                Some(Expr::String(s, _)) => s.clone(),
                                _ => {
                                    return Err(format!(
                                        "On line {}: @Pattern(\"regex\") needs a pattern in quotes.",
                                        fdec.span.line
                                    ))
                                }
                            };
                            rules.push(format!("pattern:{}", pat));
                        }
                        other => {
                            return Err(format!(
                                "On line {}: Unknown field annotation '@{}'.",
                                fdec.span.line, other
                            ));
                        }
                    }
                }
                if !rules.is_empty() {
                    field_validations.push((field_name.clone(), rules));
                }
                if !is_relation_only && !is_static {
                    let sql_type = match field_ty.as_ref().map(|t| t.name.as_str()) {
                        Some("number") | Some("yesno") => "INTEGER",
                        Some("decimal") => "REAL",
                        _ => "TEXT",
                    }
                    .to_string();
                    entity_fields.push(crate::object::EntityFieldMeta {
                        field_name: field_name.clone(),
                        column_name: col_name,
                        sql_type,
                        is_id,
                        is_auto_inc,
                        is_generated_uuid,
                        is_unique,
                        is_index,
                        is_created_at,
                        is_updated_at,
                        creatable,
                        updatable,
                        nullable,
                    });
                }
                fields.push((vis, is_static, is_fixed, field_name, field_ty, default_val));
            } else {
                let _ = self.match_kind(&TokenKind::Function);
                let method_span = self.peek().span;
                let raw_name = self.consume_ident("Expected method name inside class.")?;
                let method_name = if raw_name == "create" {
                    "init".to_string()
                } else {
                    raw_name
                };
                let m_type_params = self.parse_type_params()?;
                let (params, return_type, body) = self.parse_fn_params_and_body()?;
                methods.push((
                    vis,
                    is_static,
                    is_override,
                    FnDecl {
                        name: method_name,
                        type_params: m_type_params,
                        params,
                        return_type,
                        body,
                        decorators: m_decs,
                        span: method_span,
                    },
                ));
            }
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close the class.")?;

        let span = cls_tok.span;
        let ns_fields: Vec<(bool, String, Option<TypeAnnotation>, Option<Expr>)> = fields
            .iter()
            .filter(|(_, is_static, _, _, _, _)| !*is_static)
            .map(|(_, _, is_fixed, fname, fty, fdef)| (*is_fixed, fname.clone(), fty.clone(), fdef.clone()))
            .collect();

        let has_method = |ms: &[(Visibility, bool, bool, FnDecl)], target: &str| -> bool {
            ms.iter().any(|(_, is_st, _, f)| !*is_st && f.name == target)
        };

        if (has_constructor || has_empty_constructor) && !has_method(&methods, "init") {
            let mut params = Vec::new();
            let mut body = Vec::new();
            if has_constructor && has_empty_constructor {
                for (_, fname, fty, fdef) in &ns_fields {
                    params.push(Param {
                        name: fname.clone(),
                        is_variadic: false,
                        type_ann: fty.clone(),
                        default_value: Some(fdef.clone().unwrap_or(Expr::Null(span))),
                        decorators: Vec::new(),
                    });
                    body.push(Stmt::ExprStmt {
                        expr: Expr::Assign {
                            target: AssignTarget::Property(Box::new(Expr::This(span)), fname.clone()),
                            value: Box::new(Expr::Ident(fname.clone(), span)),
                            span,
                        },
                        span,
                    });
                }
            } else if has_constructor {
                for (_, fname, fty, fdef) in &ns_fields {
                    params.push(Param {
                        name: fname.clone(),
                        is_variadic: false,
                        type_ann: fty.clone(),
                        default_value: fdef.clone(),
                        decorators: Vec::new(),
                    });
                    body.push(Stmt::ExprStmt {
                        expr: Expr::Assign {
                            target: AssignTarget::Property(Box::new(Expr::This(span)), fname.clone()),
                            value: Box::new(Expr::Ident(fname.clone(), span)),
                            span,
                        },
                        span,
                    });
                }
            } else {
                for (_, fname, _, fdef) in &ns_fields {
                    let val = fdef.clone().unwrap_or(Expr::Null(span));
                    body.push(Stmt::ExprStmt {
                        expr: Expr::Assign {
                            target: AssignTarget::Property(Box::new(Expr::This(span)), fname.clone()),
                            value: Box::new(val),
                            span,
                        },
                        span,
                    });
                }
            }
            methods.push((
                Visibility::Public,
                false,
                false,
                FnDecl {
                    name: "init".to_string(),
                    type_params: Vec::new(),
                    params,
                    return_type: None,
                    body,
                    decorators: Vec::new(),
                    span,
                },
            ));
        }

        if has_getter {
            for (_, fname, fty, _) in &ns_fields {
                let gname = format!("get{}", capitalize_first(fname));
                if !has_method(&methods, &gname) {
                    methods.push((
                        Visibility::Public,
                        false,
                        false,
                        FnDecl {
                            name: gname,
                            type_params: Vec::new(),
                            params: Vec::new(),
                            return_type: fty.clone(),
                            body: vec![Stmt::Return {
                                value: Some(Expr::Get {
                                    object: Box::new(Expr::This(span)),
                                    name: fname.clone(),
                                    span,
                                }),
                                span,
                            }],
                            decorators: Vec::new(),
                            span,
                        },
                    ));
                }
            }
        }

        if has_setter && !has_immutable {
            for (is_fixed, fname, fty, _) in &ns_fields {
                if *is_fixed {
                    continue;
                }
                let sname = format!("set{}", capitalize_first(fname));
                if !has_method(&methods, &sname) {
                    methods.push((
                        Visibility::Public,
                        false,
                        false,
                        FnDecl {
                            name: sname,
                            type_params: Vec::new(),
                            params: vec![Param {
                                name: "value".to_string(),
                                is_variadic: false,
                                type_ann: fty.clone(),
                                default_value: None,
                                decorators: Vec::new(),
                            }],
                            return_type: None,
                            body: vec![Stmt::ExprStmt {
                                expr: Expr::Assign {
                                    target: AssignTarget::Property(
                                        Box::new(Expr::This(span)),
                                        fname.clone(),
                                    ),
                                    value: Box::new(Expr::Ident("value".to_string(), span)),
                                    span,
                                },
                                span,
                            }],
                            decorators: Vec::new(),
                            span,
                        },
                    ));
                }
            }
        }

        if has_data {
            if !has_method(&methods, "toText") {
                let mut expr = Expr::String(format!("{}(", name), span);
                for (idx, (_, fname, _, _)) in ns_fields.iter().enumerate() {
                    let prefix = if idx == 0 {
                        format!("{}: ", fname)
                    } else {
                        format!(", {}: ", fname)
                    };
                    expr = Expr::Binary {
                        left: Box::new(expr),
                        op: BinaryOp::Add,
                        right: Box::new(Expr::String(prefix, span)),
                        span,
                    };
                    let val_str = Expr::Call {
                        callee: Box::new(Expr::Ident("toText".to_string(), span)),
                        args: vec![CallArg {
                            name: None,
                            value: Expr::Get {
                                object: Box::new(Expr::This(span)),
                                name: fname.clone(),
                                span,
                            },
                        }],
                        span,
                    };
                    expr = Expr::Binary {
                        left: Box::new(expr),
                        op: BinaryOp::Add,
                        right: Box::new(val_str),
                        span,
                    };
                }
                expr = Expr::Binary {
                    left: Box::new(expr),
                    op: BinaryOp::Add,
                    right: Box::new(Expr::String(")".to_string(), span)),
                    span,
                };
                methods.push((
                    Visibility::Public,
                    false,
                    false,
                    FnDecl {
                        name: "toText".to_string(),
                        type_params: Vec::new(),
                        params: Vec::new(),
                        return_type: None,
                        body: vec![Stmt::Return {
                            value: Some(expr),
                            span,
                        }],
                        decorators: Vec::new(),
                        span,
                    },
                ));
            }

            if !has_method(&methods, "equals") {
                let mut eq_body = vec![Stmt::If {
                    cond: Expr::Is {
                        expr: Box::new(Expr::Ident("other".to_string(), span)),
                        type_name: name.clone(),
                        negated: true,
                        span,
                    },
                    then_branch: vec![Stmt::Return {
                        value: Some(Expr::Bool(false, span)),
                        span,
                    }],
                    else_branch: None,
                    span,
                }];
                for (_, fname, _, _) in &ns_fields {
                    eq_body.push(Stmt::If {
                        cond: Expr::Binary {
                            left: Box::new(Expr::Get {
                                object: Box::new(Expr::This(span)),
                                name: fname.clone(),
                                span,
                            }),
                            op: BinaryOp::Neq,
                            right: Box::new(Expr::Get {
                                object: Box::new(Expr::Ident("other".to_string(), span)),
                                name: fname.clone(),
                                span,
                            }),
                            span,
                        },
                        then_branch: vec![Stmt::Return {
                            value: Some(Expr::Bool(false, span)),
                            span,
                        }],
                        else_branch: None,
                        span,
                    });
                }
                eq_body.push(Stmt::Return {
                    value: Some(Expr::Bool(true, span)),
                    span,
                });
                methods.push((
                    Visibility::Public,
                    false,
                    false,
                    FnDecl {
                        name: "equals".to_string(),
                        type_params: Vec::new(),
                        params: vec![Param {
                            name: "other".to_string(),
                            is_variadic: false,
                            type_ann: None,
                            default_value: None,
                            decorators: Vec::new(),
                        }],
                        return_type: None,
                        body: eq_body,
                        decorators: Vec::new(),
                        span,
                    },
                ));
            }
        }

        let entity_meta = if is_entity || !entity_fields.iter().all(|f| !f.is_id) {
            let table_name = table_override.unwrap_or_else(|| pluralize_table_name(&name));
            Some(crate::object::EntityMeta {
                table_name,
                soft_delete: has_soft_delete,
                audited: has_audited,
                fields: entity_fields,
                relations: entity_relations,
            })
        } else {
            None
        };

        let has_json_meta = json_meta.style.is_some()
            || !json_meta.names.is_empty()
            || !json_meta.ignore.is_empty()
            || !json_meta.date_formats.is_empty();

        Ok(Stmt::ClassDecl {
            is_abstract,
            name,
            type_params,
            superclass,
            implements,
            fields,
            methods,
            decorators,
            field_validations,
            entity_meta,
            json_meta: if has_json_meta { Some(json_meta) } else { None },
            span,
        })
    }

    fn parse_dto_decl(&mut self, decorators: Vec<Decorator>) -> Result<Stmt, String> {
        let span = self.advance().span;
        let name = self.consume_ident("Please give a name to your dto, like: dto CreateUserDto { ... }")?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' to start the dto body.")?;

        let mut fields = Vec::new();
        let mut field_validations: Vec<(String, Vec<String>)> = Vec::new();
        let mut json_meta = crate::object::JsonClassMeta::default();
        if let Some(st) = decorators
            .iter()
            .find(|d| d.name == "JsonStyle")
            .and_then(|d| d.args.first())
            .and_then(|e| match e {
                Expr::String(s, _) => Some(s.clone()),
                _ => None,
            })
        {
            json_meta.style = Some(st);
        }
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let mut fdecs = Vec::new();
            while self.match_kind(&TokenKind::At) {
                fdecs.push(self.parse_decorator()?);
            }
            let _ = self.match_kind(&TokenKind::Set) || self.match_kind(&TokenKind::Fixed);
            let field_name = self.consume_ident("Expected field name in dto.")?;
            let field_ty = self.parse_type_annotation()?;
            let default_val = if self.match_kind(&TokenKind::Equal) {
                Some(self.parse_expression()?)
            } else {
                None
            };
            let _ = self.match_kind(&TokenKind::Comma);
            self.optional_semicolon();

            let mut rules = Vec::new();
            for fdec in &fdecs {
                match fdec.name.as_str() {
                    "Required" => rules.push("required".to_string()),
                    "NotEmpty" => rules.push("not_empty".to_string()),
                    "NotBlank" => rules.push("not_blank".to_string()),
                    "Email" => rules.push("email".to_string()),
                    "Min" => {
                        let val = fdec.args.first().ok_or_else(|| {
                            format!("On line {}: @Min(n) needs 1 number.", fdec.span.line)
                        })?;
                        rules.push(format!("minimum:{}", expr_to_rule_num(val, fdec.span.line)?));
                    }
                    "Max" => {
                        let val = fdec.args.first().ok_or_else(|| {
                            format!("On line {}: @Max(n) needs 1 number.", fdec.span.line)
                        })?;
                        rules.push(format!("maximum:{}", expr_to_rule_num(val, fdec.span.line)?));
                    }
                    "Size" => {
                        if fdec.args.len() != 2 {
                            return Err(format!("On line {}: @Size(min, max) needs 2 numbers.", fdec.span.line));
                        }
                        rules.push(format!("minimum:{}", expr_to_rule_num(&fdec.args[0], fdec.span.line)?));
                        rules.push(format!("maximum:{}", expr_to_rule_num(&fdec.args[1], fdec.span.line)?));
                    }
                    "Pattern" => {
                        let pat = match fdec.args.first() {
                            Some(Expr::String(s, _)) => s.clone(),
                            _ => return Err(format!("On line {}: @Pattern(\"regex\") needs a pattern.", fdec.span.line)),
                        };
                        rules.push(format!("pattern:{}", pat));
                    }
                    "JsonIgnore" => json_meta.ignore.push(field_name.clone()),
                    "JsonName" => {
                        if let Some(Expr::String(jn, _)) = fdec.args.first() {
                            json_meta.names.insert(field_name.clone(), jn.clone());
                        }
                    }
                    "DateFormat" => {
                        if let Some(Expr::String(df, _)) = fdec.args.first() {
                            json_meta.date_formats.insert(field_name.clone(), df.clone());
                        }
                    }
                    other => {
                        return Err(format!("On line {}: Unknown dto field annotation '@{}'.", fdec.span.line, other));
                    }
                }
            }
            if !rules.is_empty() {
                field_validations.push((field_name.clone(), rules));
            }
            fields.push((Visibility::Public, false, false, field_name, field_ty, default_val));
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close the dto.")?;

        let mut decs = decorators;
        decs.push(Decorator {
            name: "Builder".to_string(),
            args: Vec::new(),
            span,
        });

        let mut methods = Vec::new();
        let mut init_body = Vec::new();
        for (_, _, _, fname, fty, fdef) in &fields {
            let val = fdef.clone().unwrap_or(Expr::Null(span));
            init_body.push(Stmt::ExprStmt {
                expr: Expr::Assign {
                    target: AssignTarget::Property(Box::new(Expr::This(span)), fname.clone()),
                    value: Box::new(val),
                    span,
                },
                span,
            });
            methods.push((
                Visibility::Public,
                false,
                false,
                FnDecl {
                    name: format!("get{}", capitalize_first(fname)),
                    type_params: Vec::new(),
                    params: Vec::new(),
                    return_type: fty.clone(),
                    body: vec![Stmt::Return {
                        value: Some(Expr::Get {
                            object: Box::new(Expr::This(span)),
                            name: fname.clone(),
                            span,
                        }),
                        span,
                    }],
                    decorators: Vec::new(),
                    span,
                },
            ));
            methods.push((
                Visibility::Public,
                false,
                false,
                FnDecl {
                    name: format!("set{}", capitalize_first(fname)),
                    type_params: Vec::new(),
                    params: vec![Param {
                        name: "value".to_string(),
                        is_variadic: false,
                        type_ann: fty.clone(),
                        default_value: None,
                        decorators: Vec::new(),
                    }],
                    return_type: None,
                    body: vec![Stmt::ExprStmt {
                        expr: Expr::Assign {
                            target: AssignTarget::Property(Box::new(Expr::This(span)), fname.clone()),
                            value: Box::new(Expr::Ident("value".to_string(), span)),
                            span,
                        },
                        span,
                    }],
                    decorators: Vec::new(),
                    span,
                },
            ));
        }
        methods.push((
            Visibility::Public,
            false,
            false,
            FnDecl {
                name: "init".to_string(),
                type_params: Vec::new(),
                params: Vec::new(),
                return_type: None,
                body: init_body,
                decorators: Vec::new(),
                span,
            },
        ));

        let has_json_meta = json_meta.style.is_some()
            || !json_meta.names.is_empty()
            || !json_meta.ignore.is_empty()
            || !json_meta.date_formats.is_empty();

        Ok(Stmt::ClassDecl {
            is_abstract: false,
            name,
            type_params: Vec::new(),
            superclass: None,
            implements: Vec::new(),
            fields,
            methods,
            decorators: decs,
            field_validations,
            entity_meta: None,
            json_meta: if has_json_meta { Some(json_meta) } else { None },
            span,
        })
    }

    fn parse_mapper_decl(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let name = self.consume_ident("Expected mapper name, like: mapper UserMapper from User to UserDto {}")?;
        self.consume(&TokenKind::From, "Expected 'from' after mapper name.")?;
        let source_type = self.consume_ident("Expected source type after 'from'.")?;
        self.consume(&TokenKind::To, "Expected 'to' after source type.")?;
        let target_type = self.consume_ident("Expected target type after 'to'.")?;
        self.consume(&TokenKind::LeftBrace, "Expected '{' to start mapper body.")?;

        let mut mappings = Vec::new();
        let mut ignores = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let kw = self.consume_ident("Expected 'map' or 'ignore' inside mapper.")?;
            if kw == "map" {
                let target_field = self.consume_ident("Expected target field name after 'map'.")?;
                self.consume(&TokenKind::Equal, "Expected '=' after target field in 'map'.")?;
                let expr = self.parse_expression()?;
                self.optional_semicolon();
                mappings.push((target_field, expr));
            } else if kw == "ignore" {
                let f = self.consume_ident("Expected field name after 'ignore'.")?;
                self.optional_semicolon();
                ignores.push(f);
            } else {
                return Err(self.error_here("Inside mapper, use 'map field = expr' or 'ignore field'."));
            }
        }
        self.consume(&TokenKind::RightBrace, "Expected '}' to close mapper body.")?;
        Ok(Stmt::MapperDecl {
            name,
            source_type,
            target_type,
            mappings,
            ignores,
            span,
        })
    }

    fn parse_repository_decl(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let name = self.consume_ident(
            "Expected repository name after 'repository', like: repository UserRepository for User {}",
        )?;
        self.consume(
            &TokenKind::For,
            "Expected 'for' after repository name, like: repository UserRepository for User {}",
        )?;
        let entity_name = self.consume_ident("Expected entity class name after 'for'.")?;
        self.consume(
            &TokenKind::LeftBrace,
            "Expected '{' to start repository body.",
        )?;
        let mut methods = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let mut m_decs = Vec::new();
            while self.match_kind(&TokenKind::At) {
                m_decs.push(self.parse_decorator()?);
            }
            let _ = self.match_kind(&TokenKind::Function);
            let m_span = self.peek().span;
            let m_name = self.consume_ident("Expected method name inside repository.")?;
            let m_tp = self.parse_type_params()?;
            let (params, return_type, body) = self.parse_fn_params_and_body()?;
            methods.push(FnDecl {
                name: m_name,
                type_params: m_tp,
                params,
                return_type,
                body,
                decorators: m_decs,
                span: m_span,
            });
        }
        self.consume(
            &TokenKind::RightBrace,
            "Expected '}' to close repository body.",
        )?;
        Ok(Stmt::RepositoryDecl {
            name,
            entity_name,
            methods,
            span,
        })
    }

    fn parse_statement(&mut self) -> Result<Stmt, String> {
        if let TokenKind::Identifier(ref word) = self.peek().kind {
            if let Some(hint) = teacher_keyword_hint(word) {
                return Err(self.error_here(hint));
            }
        }

        match self.peek().kind {
            TokenKind::If => self.parse_if(),
            TokenKind::While => self.parse_while(),
            TokenKind::For => self.parse_for(),
            TokenKind::Repeat => self.parse_repeat(),
            TokenKind::Break => {
                let span = self.advance().span;
                self.optional_semicolon();
                Ok(Stmt::Break(span))
            }
            TokenKind::Continue => {
                let span = self.advance().span;
                self.optional_semicolon();
                Ok(Stmt::Continue(span))
            }
            TokenKind::Match => self.parse_match(),
            TokenKind::Return => self.parse_return(),
            TokenKind::Show => self.parse_show(),
            TokenKind::Try => self.parse_try_catch(),
            TokenKind::Throw => self.parse_throw(),
            TokenKind::Cleanup => {
                let span = self.advance().span;
                let body = if self.match_kind(&TokenKind::LeftBrace) {
                    self.parse_block_stmts()?
                } else {
                    vec![self.parse_statement()?]
                };
                Ok(Stmt::Cleanup { body, span })
            }
            TokenKind::Spawn => {
                let span = self.advance().span;
                self.consume(&TokenKind::LeftBrace, "I expected '{' after 'spawn'.")?;
                let body = self.parse_block_stmts()?;
                Ok(Stmt::Spawn { body, span })
            }
            TokenKind::Sleep => {
                let span = self.advance().span;
                let duration = self.parse_expression()?;
                self.optional_semicolon();
                Ok(Stmt::Sleep { duration, span })
            }
            TokenKind::LeftBrace => {
                let span = self.advance().span;
                let stmts = self.parse_block_stmts()?;
                Ok(Stmt::Block { stmts, span })
            }
            _ => {
                let span = self.peek().span;
                let expr = self.parse_expression()?;
                self.optional_semicolon();
                Ok(Stmt::ExprStmt { expr, span })
            }
        }
    }

    fn parse_block_stmts(&mut self) -> Result<Vec<Stmt>, String> {
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            stmts.push(self.parse_declaration()?);
        }
        self.consume(&TokenKind::RightBrace, "I expected a closing '}' to finish this block.")?;
        Ok(stmts)
    }

    fn parse_if(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let has_paren = self.match_kind(&TokenKind::LeftParen);
        let cond = self.parse_nullish()?;
        if has_paren {
            self.consume(&TokenKind::RightParen, "I expected ')' after the 'if' condition.")?;
        }
        let then_branch = if self.match_kind(&TokenKind::LeftBrace) {
            self.parse_block_stmts()?
        } else {
            vec![self.parse_statement()?]
        };

        let else_branch = if self.match_kind(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                Some(vec![self.parse_if()?])
            } else {
                self.consume(&TokenKind::LeftBrace, "I expected '{' after 'else'.")?;
                Some(self.parse_block_stmts()?)
            }
        } else {
            None
        };

        Ok(Stmt::If {
            cond,
            then_branch,
            else_branch,
            span,
        })
    }

    fn parse_while(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let has_paren = self.match_kind(&TokenKind::LeftParen);
        let cond = self.parse_expression()?;
        if has_paren {
            self.consume(&TokenKind::RightParen, "I expected ')' after the condition.")?;
        }
        self.consume(&TokenKind::LeftBrace, "I expected '{' before the loop body.")?;
        let body = self.parse_block_stmts()?;
        Ok(Stmt::While { cond, body, span })
    }

    fn parse_repeat(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        if self.match_kind(&TokenKind::While) {
            let cond = self.parse_expression()?;
            self.consume(&TokenKind::LeftBrace, "I expected '{' after the condition in 'repeat while'.")?;
            let body = self.parse_block_stmts()?;
            return Ok(Stmt::While { cond, body, span });
        }
        let count = self.parse_expression()?;
        if matches!(&self.peek().kind, TokenKind::Identifier(w) if w == "times") {
            self.advance();
        }
        self.consume(&TokenKind::LeftBrace, "I expected '{' after the repeat count.")?;
        let body = self.parse_block_stmts()?;
        Ok(Stmt::Repeat { count, body, span })
    }

    fn parse_for(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        if !self.check(&TokenKind::LeftParen) {
            let had_each = self.match_ident_word("each");
            let var_name = self.consume_ident("Please give a loop variable name, like 'item' or 'i'.")?;
            if !had_each && self.match_kind(&TokenKind::From) {
                let start = self.parse_expression()?;
                self.consume(&TokenKind::To, "I expected 'to' after the start value (example: for i from 1 to 5).")?;
                let end = self.parse_expression()?;
                self.consume(&TokenKind::LeftBrace, "I expected '{' to start the loop body.")?;
                let body = self.parse_block_stmts()?;
                return Ok(Stmt::ForRange {
                    var_name,
                    start,
                    end,
                    body,
                    span,
                });
            }
            self.consume(&TokenKind::In, "I expected 'in' after the loop variable (example: for each item in items).")?;
            let iterable = self.parse_expression()?;
            self.consume(&TokenKind::LeftBrace, "I expected '{' to start the loop body.")?;
            let body = self.parse_block_stmts()?;
            return Ok(Stmt::ForIn {
                var_name,
                iterable,
                body,
                span,
            });
        }

        self.consume(&TokenKind::LeftParen, "I expected '(' after 'for'.")?;
        if self.check(&TokenKind::Set)
            && self.peek_offset(2).map_or(false, |t| t.kind == TokenKind::In)
        {
            self.advance();
            let var_name = self.consume_ident("Expected loop variable name.")?;
            self.consume(&TokenKind::In, "I expected 'in'.")?;
            let iterable = self.parse_expression()?;
            self.consume(&TokenKind::RightParen, "I expected ')' after for-in clause.")?;
            self.consume(&TokenKind::LeftBrace, "I expected '{' before loop body.")?;
            let body = self.parse_block_stmts()?;
            return Ok(Stmt::ForIn {
                var_name,
                iterable,
                body,
                span,
            });
        }

        let init = if self.match_kind(&TokenKind::Semicolon) {
            None
        } else if self.check(&TokenKind::Set) {
            Some(Box::new(self.parse_var_decl(false)?))
        } else {
            let s = self.peek().span;
            let e = self.parse_expression()?;
            self.consume(&TokenKind::Semicolon, "I expected ';' after loop initializer.")?;
            Some(Box::new(Stmt::ExprStmt { expr: e, span: s }))
        };

        let cond = if !self.check(&TokenKind::Semicolon) {
            Some(self.parse_expression()?)
        } else {
            None
        };
        self.consume(&TokenKind::Semicolon, "I expected ';' after loop condition.")?;

        let incr = if !self.check(&TokenKind::RightParen) {
            Some(self.parse_expression()?)
        } else {
            None
        };
        self.consume(&TokenKind::RightParen, "I expected ')' after loop header.")?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' before loop body.")?;
        let body = self.parse_block_stmts()?;

        Ok(Stmt::For {
            init,
            cond,
            incr,
            body,
            span,
        })
    }

    fn parse_match_expr(&mut self) -> Result<Expr, String> {
        let span = self.advance().span;
        let value = self.parse_expression()?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' after 'match' value.")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let pattern = if self.match_kind(&TokenKind::Else) {
                MatchPattern::Wildcard
            } else if let TokenKind::Identifier(ref s) = self.peek().kind {
                if s == "_" {
                    self.advance();
                    MatchPattern::Wildcard
                } else if s == "Ok" {
                    self.advance();
                    self.consume(&TokenKind::LeftParen, "I expected '(' after 'Ok'.")?;
                    let b = self.consume_ident("Expected variable name inside Ok(...).")?;
                    self.consume(&TokenKind::RightParen, "I expected ')' after Ok variable.")?;
                    MatchPattern::Ok(b)
                } else if s == "Err" {
                    self.advance();
                    self.consume(&TokenKind::LeftParen, "I expected '(' after 'Err'.")?;
                    let b = self.consume_ident("Expected variable name inside Err(...).")?;
                    self.consume(&TokenKind::RightParen, "I expected ')' after Err variable.")?;
                    MatchPattern::Err(b)
                } else {
                    MatchPattern::Literal(self.parse_expression()?)
                }
            } else {
                MatchPattern::Literal(self.parse_expression()?)
            };
            self.consume(&TokenKind::FatArrow, "I expected '=>' after match pattern.")?;
            let expr = self.parse_expression()?;
            let _ = self.match_kind(&TokenKind::Comma);
            arms.push((pattern, expr));
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close 'match'.")?;
        Ok(Expr::Match {
            value: Box::new(value),
            arms,
            span,
        })
    }

    fn parse_match(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let value = self.parse_expression()?;
        self.consume(&TokenKind::LeftBrace, "I expected '{' after 'match' value.")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RightBrace) && !self.is_at_end() {
            let arm_span = self.peek().span;
            let pattern = if self.match_kind(&TokenKind::Else) {
                MatchPattern::Wildcard
            } else if let TokenKind::Identifier(ref s) = self.peek().kind {
                if s == "_" {
                    self.advance();
                    MatchPattern::Wildcard
                } else if s == "when" {
                    self.advance();
                    let b = self.consume_ident("Expected variable name after 'when'.")?;
                    MatchPattern::Binding(b)
                } else if s == "Ok" {
                    self.advance();
                    self.consume(&TokenKind::LeftParen, "I expected '(' after 'Ok'.")?;
                    let b = self.consume_ident("Expected variable name inside Ok(...).")?;
                    self.consume(&TokenKind::RightParen, "I expected ')' after Ok variable.")?;
                    MatchPattern::Ok(b)
                } else if s == "Err" {
                    self.advance();
                    self.consume(&TokenKind::LeftParen, "I expected '(' after 'Err'.")?;
                    let b = self.consume_ident("Expected variable name inside Err(...).")?;
                    self.consume(&TokenKind::RightParen, "I expected ')' after Err variable.")?;
                    MatchPattern::Err(b)
                } else {
                    MatchPattern::Literal(self.parse_expression()?)
                }
            } else {
                MatchPattern::Literal(self.parse_expression()?)
            };
            let guard = if matches!(&self.peek().kind, TokenKind::Identifier(w) if w == "where") {
                self.advance();
                Some(self.parse_expression()?)
            } else {
                None
            };
            self.consume(&TokenKind::FatArrow, "I expected '=>' after match pattern.")?;
            let body = if self.match_kind(&TokenKind::LeftBrace) {
                self.parse_block_stmts()?
            } else {
                vec![self.parse_statement()?]
            };
            let _ = self.match_kind(&TokenKind::Comma);
            arms.push(MatchArm {
                pattern,
                guard,
                body,
                span: arm_span,
            });
        }
        self.consume(&TokenKind::RightBrace, "I expected '}' to close match block.")?;
        Ok(Stmt::Match { value, arms, span })
    }

    fn parse_return(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let value = if !self.check(&TokenKind::Semicolon)
            && !self.check(&TokenKind::RightBrace)
            && !self.is_at_end()
            && self.peek().span.line == span.line
        {
            Some(self.parse_expression()?)
        } else {
            None
        };
        self.optional_semicolon();
        Ok(Stmt::Return { value, span })
    }

    fn parse_show(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        self.consume(&TokenKind::LeftParen, "I expected '(' after 'show', like show(\"Hello!\").")?;
        let value = self.parse_expression()?;
        self.consume(&TokenKind::RightParen, "I expected ')' after the value inside show(...).")?;
        self.optional_semicolon();
        Ok(Stmt::Show { value, span })
    }

    fn parse_try_catch(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        self.consume(&TokenKind::LeftBrace, "I expected '{' to start the 'try' block.")?;
        let try_body = self.parse_block_stmts()?;
        let mut catches = Vec::new();
        while self.match_kind(&TokenKind::Catch) {
            let cspan = self.previous().span;
            let has_paren = self.match_kind(&TokenKind::LeftParen);
            let first = self.consume_ident(
                "Expected an error type or variable name after 'catch' (example: catch err { ... } or catch DatabaseError as err { ... }).",
            )?;
            let (error_type, var_name) = if !has_paren && self.match_ident_word("as") {
                let v = self.consume_ident("Expected a variable name after 'as', like 'err'.")?;
                (Some(first), v)
            } else {
                (None, first)
            };
            if has_paren {
                self.consume(&TokenKind::RightParen, "I expected ')' after catch variable.")?;
            }
            self.consume(&TokenKind::LeftBrace, "I expected '{' to start the catch block.")?;
            let body = self.parse_block_stmts()?;
            catches.push(CatchClause {
                error_type,
                var_name,
                body,
                span: cspan,
            });
        }
        let finally_body = if self.match_kind(&TokenKind::Finally) {
            self.consume(&TokenKind::LeftBrace, "I expected '{' after 'finally'.")?;
            self.parse_block_stmts()?
        } else {
            Vec::new()
        };
        if catches.is_empty() && finally_body.is_empty() {
            return Err(self.error_here(
                "I expected 'catch err { ... }' or 'catch ErrorType as err { ... }' after the 'try' block.",
            ));
        }
        Ok(Stmt::TryCatch {
            try_body,
            catches,
            finally_body,
            span,
        })
    }

    fn parse_throw(&mut self) -> Result<Stmt, String> {
        let span = self.advance().span;
        let value = self.parse_expression()?;
        self.optional_semicolon();
        Ok(Stmt::Throw { value, span })
    }

    pub fn parse_expression(&mut self) -> Result<Expr, String> {
        self.parse_assignment()
    }

    fn parse_assignment(&mut self) -> Result<Expr, String> {
        let expr = self.parse_nullish()?;
        if self.match_any(&[
            TokenKind::Equal,
            TokenKind::PlusEqual,
            TokenKind::MinusEqual,
            TokenKind::StarEqual,
            TokenKind::SlashEqual,
        ]) {
            let tok = self.previous().clone();
            let rhs = self.parse_assignment()?;
            let target = match expr.clone() {
                Expr::Ident(name, _) => AssignTarget::Var(name),
                Expr::Get { object, name, .. } => AssignTarget::Property(object, name),
                Expr::Index { object, index, .. } => AssignTarget::Index(object, index),
                _ => return Err(self.error_at(tok.span, "You can only assign a value to a variable, property, or list/record item.")),
            };
            let value = match tok.kind {
                TokenKind::Equal => rhs,
                TokenKind::PlusEqual => Expr::Binary {
                    left: Box::new(expr),
                    op: BinaryOp::Add,
                    right: Box::new(rhs),
                    span: tok.span,
                },
                TokenKind::MinusEqual => Expr::Binary {
                    left: Box::new(expr),
                    op: BinaryOp::Sub,
                    right: Box::new(rhs),
                    span: tok.span,
                },
                TokenKind::StarEqual => Expr::Binary {
                    left: Box::new(expr),
                    op: BinaryOp::Mul,
                    right: Box::new(rhs),
                    span: tok.span,
                },
                TokenKind::SlashEqual => Expr::Binary {
                    left: Box::new(expr),
                    op: BinaryOp::Div,
                    right: Box::new(rhs),
                    span: tok.span,
                },
                _ => unreachable!(),
            };
            return Ok(Expr::Assign {
                target,
                value: Box::new(value),
                span: tok.span,
            });
        }
        if self.check(&TokenKind::If) && self.peek().span.line == self.previous().span.line {
            let span = self.advance().span;
            let cond = self.parse_nullish()?;
            self.consume(
                &TokenKind::Else,
                "I expected 'else' after the condition in single-line 'if ... else'.",
            )?;
            let else_expr = self.parse_expression()?;
            return Ok(Expr::Ternary {
                cond: Box::new(cond),
                then_expr: Box::new(expr),
                else_expr: Box::new(else_expr),
                span,
            });
        }
        Ok(expr)
    }

    fn parse_nullish(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_or()?;
        while self.match_kind(&TokenKind::QuestionQuestion) || self.match_kind(&TokenKind::Or) {
            let span = self.previous().span;
            let right = self.parse_or()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::NullishCoalesce,
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_or(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_and()?;
        while self.match_kind(&TokenKind::OrOr) {
            let span = self.previous().span;
            let right = self.parse_and()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::Or,
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_and(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_equality()?;
        while self.match_kind(&TokenKind::AndAnd) {
            let span = self.previous().span;
            let right = self.parse_equality()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op: BinaryOp::And,
                right: Box::new(right),
                span,
            };
        }
        Ok(expr)
    }

    fn parse_equality(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_comparison()?;
        while self.match_any(&[TokenKind::EqualEqual, TokenKind::BangEqual]) {
            let tok = self.previous().clone();
            let op = match tok.kind {
                TokenKind::EqualEqual => BinaryOp::Eq,
                TokenKind::BangEqual => BinaryOp::Neq,
                _ => unreachable!(),
            };
            let right = self.parse_comparison()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
                span: tok.span,
            };
        }
        Ok(expr)
    }

    fn parse_comparison(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_term()?;
        while self.match_any(&[
            TokenKind::Greater,
            TokenKind::GreaterEqual,
            TokenKind::Less,
            TokenKind::LessEqual,
            TokenKind::In,
        ]) {
            let tok = self.previous().clone();
            let op = match tok.kind {
                TokenKind::Greater => BinaryOp::Gt,
                TokenKind::GreaterEqual => BinaryOp::Ge,
                TokenKind::Less => BinaryOp::Lt,
                TokenKind::LessEqual => BinaryOp::Le,
                TokenKind::In => BinaryOp::In,
                _ => unreachable!(),
            };
            let right = self.parse_term()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
                span: tok.span,
            };
        }
        while self.match_kind(&TokenKind::Is) {
            let span = self.previous().span;
            let negated = self.match_ident_word("not");
            let type_name = if self.match_kind(&TokenKind::Null) {
                "null".to_string()
            } else {
                self.consume_ident(
                    "Please write a type or state after 'is' (example: is empty, is blank, is null, is text, or is User).",
                )?
            };
            expr = Expr::Is {
                expr: Box::new(expr),
                type_name,
                negated,
                span,
            };
        }
        Ok(expr)
    }

    fn parse_term(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_factor()?;
        while self.match_any(&[TokenKind::Plus, TokenKind::Minus]) {
            let tok = self.previous().clone();
            let op = match tok.kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => unreachable!(),
            };
            let right = self.parse_factor()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
                span: tok.span,
            };
        }
        Ok(expr)
    }

    fn parse_factor(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_unary()?;
        while self.match_any(&[TokenKind::Star, TokenKind::Slash, TokenKind::Percent]) {
            let tok = self.previous().clone();
            let op = match tok.kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Mod,
                _ => unreachable!(),
            };
            let right = self.parse_unary()?;
            expr = Expr::Binary {
                left: Box::new(expr),
                op,
                right: Box::new(right),
                span: tok.span,
            };
        }
        Ok(expr)
    }

    fn parse_unary(&mut self) -> Result<Expr, String> {
        if self.match_any(&[TokenKind::Bang, TokenKind::Minus]) {
            let tok = self.previous().clone();
            let op = match tok.kind {
                TokenKind::Bang => UnaryOp::Not,
                TokenKind::Minus => UnaryOp::Neg,
                _ => unreachable!(),
            };
            let right = self.parse_unary()?;
            return Ok(Expr::Unary {
                op,
                right: Box::new(right),
                span: tok.span,
            });
        }
        self.parse_call()
    }

    fn parse_call(&mut self) -> Result<Expr, String> {
        let mut expr = self.parse_primary()?;
        loop {
            if self.match_kind(&TokenKind::LeftParen) {
                let span = self.previous().span;
                let args = self.parse_call_args()?;
                expr = Expr::Call {
                    callee: Box::new(expr),
                    args,
                    span,
                };
            } else if self.match_kind(&TokenKind::Dot) {
                let span = self.previous().span;
                let name = self.consume_member_name("Expected property or method name after '.'.")?;
                expr = Expr::Get {
                    object: Box::new(expr),
                    name,
                    span,
                };
            } else if self.match_kind(&TokenKind::QuestionDot) {
                let span = self.previous().span;
                let name = self.consume_member_name("Expected property name after '?.'.")?;
                expr = Expr::OptionalGet {
                    object: Box::new(expr),
                    name,
                    span,
                };
            } else if self.match_kind(&TokenKind::Question) {
                let span = self.previous().span;
                expr = Expr::TryProp {
                    expr: Box::new(expr),
                    span,
                };
            } else if self.match_kind(&TokenKind::LeftBracket) {
                let span = self.previous().span;
                let index = self.parse_expression()?;
                self.consume(&TokenKind::RightBracket, "I expected ']' after index.")?;
                expr = Expr::Index {
                    object: Box::new(expr),
                    index: Box::new(index),
                    span,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_call_args(&mut self) -> Result<Vec<CallArg>, String> {
        let mut args = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                let arg = if matches!(self.peek().kind, TokenKind::Identifier(_))
                    && self.peek_offset(1).map_or(false, |t| t.kind == TokenKind::Colon)
                {
                    let name = self.consume_ident("Expected argument name.")?;
                    self.advance(); // ':'
                    let value = self.parse_expression()?;
                    CallArg {
                        name: Some(name),
                        value,
                    }
                } else {
                    CallArg {
                        name: None,
                        value: self.parse_expression()?,
                    }
                };
                args.push(arg);
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        self.consume(&TokenKind::RightParen, "I expected ')' after arguments.")?;
        Ok(args)
    }

    fn parse_arrow_body(&mut self, span: Span) -> Result<Vec<Stmt>, String> {
        if self.match_kind(&TokenKind::LeftBrace) {
            self.parse_block_stmts()
        } else {
            let e = self.parse_expression()?;
            Ok(vec![Stmt::Return {
                value: Some(e),
                span,
            }])
        }
    }

    fn try_parse_paren_arrow(&mut self) -> Option<Vec<Param>> {
        let saved = self.current;
        if !self.match_kind(&TokenKind::LeftParen) {
            return None;
        }
        let mut params = Vec::new();
        if !self.check(&TokenKind::RightParen) {
            loop {
                let name = match self.peek().kind.clone() {
                    TokenKind::Identifier(n) => {
                        self.advance();
                        n
                    }
                    _ => {
                        self.current = saved;
                        return None;
                    }
                };
                params.push(Param {
                    name,
                    is_variadic: false,
                    type_ann: None,
                    default_value: None,
                    decorators: Vec::new(),
                });
                if !self.match_kind(&TokenKind::Comma) {
                    break;
                }
            }
        }
        if !self.match_kind(&TokenKind::RightParen) || !self.check(&TokenKind::FatArrow) {
            self.current = saved;
            return None;
        }
        Some(params)
    }

    fn parse_primary(&mut self) -> Result<Expr, String> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Int(v) => {
                self.advance();
                if let TokenKind::Identifier(ref unit) = self.peek().kind {
                    if unit == "millisecond" || unit == "milliseconds" {
                        self.advance();
                        return Ok(Expr::Float((v as f64) / 1000.0, tok.span));
                    }
                }
                let mut secs = v;
                if let TokenKind::Identifier(ref unit) = self.peek().kind {
                    let mult = match unit.as_str() {
                        "second" | "seconds" => Some(1),
                        "minute" | "minutes" => Some(60),
                        "hour" | "hours" => Some(3600),
                        "day" | "days" => Some(86400),
                        _ => None,
                    };
                    if let Some(m) = mult {
                        self.advance();
                        secs = v.saturating_mul(m);
                    }
                }
                Ok(Expr::Int(secs, tok.span))
            }
            TokenKind::Float(v) => {
                self.advance();
                Ok(Expr::Float(v, tok.span))
            }
            TokenKind::True => {
                self.advance();
                Ok(Expr::Bool(true, tok.span))
            }
            TokenKind::False => {
                self.advance();
                Ok(Expr::Bool(false, tok.span))
            }
            TokenKind::Null => {
                self.advance();
                Ok(Expr::Null(tok.span))
            }
            TokenKind::Set => {
                self.advance();
                Ok(Expr::Ident("set".to_string(), tok.span))
            }
            TokenKind::Match => self.parse_match_expr(),
            TokenKind::Maybe => {
                self.advance();
                let inner = self.parse_call()?;
                Ok(make_optional_chain(inner))
            }
            TokenKind::String(s) => {
                self.advance();
                Ok(Expr::String(s, tok.span))
            }
            TokenKind::This => {
                self.advance();
                Ok(Expr::This(tok.span))
            }
            TokenKind::Super => {
                self.advance();
                self.consume(&TokenKind::Dot, "I expected '.' after 'super'.")?;
                let raw = self.consume_ident("Expected parent method name after 'super.'.")?;
                let method = if raw == "create" {
                    "init".to_string()
                } else {
                    raw
                };
                Ok(Expr::Super(method, tok.span))
            }
            TokenKind::Make => {
                self.advance();
                let class_name = self.consume_ident("Please write a class name after 'make', like make User(\"Budi\").")?;
                if self.match_kind(&TokenKind::Less) {
                    while !self.check(&TokenKind::Greater) && !self.is_at_end() {
                        self.advance();
                    }
                    self.consume(&TokenKind::Greater, "I expected '>' after type arguments.")?;
                }
                self.consume(&TokenKind::LeftParen, "I expected '(' after the class name in 'make'.")?;
                let args = self.parse_call_args()?;
                Ok(Expr::Make {
                    class_name,
                    args,
                    span: tok.span,
                })
            }
            TokenKind::Function => {
                self.advance();
                let (params, return_type, body) = self.parse_fn_params_and_body()?;
                Ok(Expr::FnExpr {
                    params,
                    return_type,
                    body,
                    span: tok.span,
                })
            }
            TokenKind::Background => {
                self.advance();
                if self.check(&TokenKind::Function) {
                    let func = self.parse_primary()?;
                    return Ok(Expr::BackgroundFn {
                        func: Box::new(func),
                        span: tok.span,
                    });
                }
                self.consume(
                    &TokenKind::LeftBrace,
                    "I expected '{' or 'function()' after 'background'.",
                )?;
                let body = self.parse_block_stmts()?;
                Ok(Expr::Background {
                    body,
                    span: tok.span,
                })
            }
            TokenKind::Wait => {
                self.advance();
                self.consume(
                    &TokenKind::For,
                    "I expected 'for' after 'wait' (for example: wait for task).",
                )?;
                let all = if let TokenKind::Identifier(ref w) = self.peek().kind {
                    if w == "all" {
                        self.advance();
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };
                let target = self.parse_expression()?;
                Ok(Expr::WaitFor {
                    target: Box::new(target),
                    all,
                    span: tok.span,
                })
            }
            TokenKind::Identifier(name) => {
                if let Some(hint) = teacher_keyword_hint(&name) {
                    return Err(self.error_here(hint));
                }
                self.advance();
                if self.match_kind(&TokenKind::FatArrow) {
                    let body = self.parse_arrow_body(tok.span)?;
                    return Ok(Expr::FnExpr {
                        params: vec![Param {
                            name,
                            is_variadic: false,
                            type_ann: None,
                            default_value: None,
                            decorators: Vec::new(),
                        }],
                        return_type: None,
                        body,
                        span: tok.span,
                    });
                }
                Ok(Expr::Ident(name, tok.span))
            }
            TokenKind::LeftParen => {
                if let Some(params) = self.try_parse_paren_arrow() {
                    self.consume(&TokenKind::FatArrow, "I expected '=>'.")?;
                    let body = self.parse_arrow_body(tok.span)?;
                    return Ok(Expr::FnExpr {
                        params,
                        return_type: None,
                        body,
                        span: tok.span,
                    });
                }
                self.advance();
                let expr = self.parse_expression()?;
                self.consume(&TokenKind::RightParen, "I expected ')' after expression.")?;
                Ok(expr)
            }
            TokenKind::LeftBracket => {
                self.advance();
                let mut elements = Vec::new();
                if !self.check(&TokenKind::RightBracket) {
                    loop {
                        elements.push(self.parse_expression()?);
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                        if self.check(&TokenKind::RightBracket) {
                            break;
                        }
                    }
                }
                self.consume(&TokenKind::RightBracket, "I expected ']' to close the list.")?;
                Ok(Expr::List {
                    elements,
                    span: tok.span,
                })
            }
            TokenKind::LeftBrace => {
                self.advance();
                let mut entries = Vec::new();
                if !self.check(&TokenKind::RightBrace) {
                    loop {
                        let key = if let TokenKind::String(k) = &self.peek().kind {
                            let s = k.clone();
                            self.advance();
                            s
                        } else {
                            self.consume_member_name("Expected a field name in record literal, like { name: \"Budi\" }.")?
                        };
                        self.consume(&TokenKind::Colon, "I expected ':' after field name in record.")?;
                        let val = self.parse_expression()?;
                        entries.push((key, val));
                        if !self.match_kind(&TokenKind::Comma) {
                            break;
                        }
                        if self.check(&TokenKind::RightBrace) {
                            break;
                        }
                    }
                }
                self.consume(&TokenKind::RightBrace, "I expected '}' to close the record.")?;
                Ok(Expr::Record {
                    entries,
                    span: tok.span,
                })
            }
            _ => Err(self.error_here("I did not understand this part of the expression.")),
        }
    }

    fn optional_semicolon(&mut self) {
        let _ = self.match_kind(&TokenKind::Semicolon);
    }

    fn is_at_end(&self) -> bool {
        self.peek().kind == TokenKind::Eof
    }

    fn peek(&self) -> &Token {
        &self.tokens[self.current]
    }

    fn peek_offset(&self, offset: usize) -> Option<&Token> {
        self.tokens.get(self.current + offset)
    }

    fn previous(&self) -> &Token {
        &self.tokens[self.current - 1]
    }

    fn advance(&mut self) -> &Token {
        if !self.is_at_end() {
            self.current += 1;
        }
        self.previous()
    }

    fn check(&self, kind: &TokenKind) -> bool {
        if self.is_at_end() {
            return false;
        }
        std::mem::discriminant(&self.peek().kind) == std::mem::discriminant(kind)
    }

    fn match_kind(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn match_any(&mut self, kinds: &[TokenKind]) -> bool {
        for k in kinds {
            if self.check(k) {
                self.advance();
                return true;
            }
        }
        false
    }

    fn match_ident_word(&mut self, word: &str) -> bool {
        if let TokenKind::Identifier(ref name) = self.peek().kind {
            if name == word {
                self.advance();
                return true;
            }
        }
        false
    }

    fn consume_word(&mut self, word: &str, msg: &str) -> Result<(), String> {
        if self.match_ident_word(word) {
            Ok(())
        } else {
            Err(self.error_here(msg))
        }
    }

    fn consume(&mut self, kind: &TokenKind, msg: &str) -> Result<&Token, String> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.error_here(msg))
        }
    }

    fn consume_member_name(&mut self, msg: &str) -> Result<String, String> {
        let tok = self.peek().clone();
        match &tok.kind {
            TokenKind::Identifier(s) => {
                let s = s.clone();
                self.advance();
                Ok(s)
            }
            TokenKind::Set
            | TokenKind::Fixed
            | TokenKind::Static
            | TokenKind::In
            | TokenKind::Is
            | TokenKind::To
            | TokenKind::Or
            | TokenKind::From
            | TokenKind::Wait
            | TokenKind::Sleep
            | TokenKind::Many
            | TokenKind::Cleanup
            | TokenKind::Alias
            | TokenKind::Extend
            | TokenKind::Maybe
            | TokenKind::Match => {
                self.advance();
                Ok(tok.lexeme)
            }
            _ => Err(self.error_here(msg)),
        }
    }

    fn consume_ident(&mut self, msg: &str) -> Result<String, String> {
        match self.peek().kind.clone() {
            TokenKind::Identifier(name) => {
                self.advance();
                Ok(name)
            }
            _ => Err(self.error_here(msg)),
        }
    }

    fn error_here(&self, msg: &str) -> String {
        let t = self.peek();
        if t.kind == TokenKind::Eof {
            format!(
                "On line {} (column {}): {} — the file ended before it was finished.",
                t.span.line, t.span.col, msg
            )
        } else {
            format!(
                "On line {} (column {}), near '{}': {}",
                t.span.line, t.span.col, t.lexeme, msg
            )
        }
    }

    fn error_at(&self, span: Span, msg: &str) -> String {
        format!("On line {} (column {}): {}", span.line, span.col, msg)
    }
}

fn teacher_keyword_hint(word: &str) -> Option<&'static str> {
    match word {
        "fn" => Some("Xiaolang uses 'function' instead of 'fn' (example: function greet(name) { ... })."),
        "let" | "var" => Some("Xiaolang uses 'set' to create a variable (example: set name = \"Budi\")."),
        "const" => Some("Xiaolang uses 'fixed' for constants (example: fixed appName = \"My App\")."),
        "otherwise" => Some("Xiaolang uses 'else' instead of 'otherwise' (example: if ok { ... } else { ... })."),
        "print" => Some("Xiaolang uses 'show(...)' instead of 'print(...)' (example: show(\"Hello!\"))."),
        "new" => Some("Xiaolang uses 'make' instead of 'new' (example: make User(\"Budi\"))."),
        _ => None,
    }
}

fn make_optional_chain(expr: Expr) -> Expr {
    match expr {
        Expr::Get { object, name, span } => Expr::OptionalGet {
            object: Box::new(make_optional_chain(*object)),
            name,
            span,
        },
        other => other,
    }
}

fn capitalize_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        None => String::new(),
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
    }
}

pub fn to_snake_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    for (i, ch) in s.chars().enumerate() {
        if ch.is_uppercase() {
            if i > 0 {
                out.push('_');
            }
            for lc in ch.to_lowercase() {
                out.push(lc);
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn pluralize_table_name(name: &str) -> String {
    let lower = name.to_lowercase();
    if lower.ends_with('s') || lower.ends_with('x') || lower.ends_with("ch") || lower.ends_with("sh") {
        format!("{}es", lower)
    } else if lower.ends_with('y') && !lower.ends_with("ay") && !lower.ends_with("ey") && !lower.ends_with("oy") && !lower.ends_with("uy") {
        format!("{}ies", &lower[..lower.len() - 1])
    } else {
        format!("{}s", lower)
    }
}

fn expr_to_rule_num(expr: &Expr, line: usize) -> Result<String, String> {
    match expr {
        Expr::Int(i, _) => Ok(i.to_string()),
        Expr::Float(f, _) => Ok(f.to_string()),
        Expr::Unary {
            op: UnaryOp::Neg,
            right,
            ..
        } => match right.as_ref() {
            Expr::Int(i, _) => Ok(format!("-{}", i)),
            Expr::Float(f, _) => Ok(format!("-{}", f)),
            _ => Err(format!("On line {}: Expected a number in validation annotation.", line)),
        },
        _ => Err(format!("On line {}: Expected a number in validation annotation.", line)),
    }
}
