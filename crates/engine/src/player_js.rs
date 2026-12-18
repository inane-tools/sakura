//! YouTube scrambles stream addresses; its own player script holds the code that unscrambles them.
//! This cuts that code (a few functions out of ~3 MB) out of the script once per player version,
//! and runs only the cut-out piece, in an engine that can reach neither files nor the network.
use boa_engine::{Context, Source};
use oxc_allocator::Allocator;
use oxc_ast::ast::*;
use oxc_ast_visit::{Visit, walk};
use oxc_parser::Parser;
use oxc_semantic::{Scoping, SemanticBuilder};
use oxc_span::{GetSpan, SourceType, Span};
use std::collections::{BTreeSet, HashMap, HashSet};

/// The part of the player script that is needed. Small enough to keep on disk.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct PlayerCode {
    pub signature_timestamp: u32,
    script: String,
}

/// A top-level statement (or one declarator of it) and the names it needs.
struct Unit {
    span: Span,
    kind: Kind,
    owner: String,
    needs: HashSet<String>,
}
#[derive(PartialEq)]
enum Kind {
    Declarator,
    Function,
    Statement,
}

/// Collects names from the script's own top level: `Foo`, or `g.foo` for its shared namespace.
struct Needs<'s> {
    scoping: &'s Scoping,
    top: oxc_semantic::ScopeId,
    namespace: &'s str,
    found: HashSet<String>,
}
impl Needs<'_> {
    fn top_level<'a>(&self, id: &'a IdentifierReference) -> Option<&'a str> {
        let symbol = self.scoping.get_reference(id.reference_id()).symbol_id()?;
        (self.scoping.symbol_scope_id(symbol) == self.top).then_some(id.name.as_str())
    }
}
impl<'a> Visit<'a> for Needs<'_> {
    fn visit_static_member_expression(&mut self, it: &StaticMemberExpression<'a>) {
        if let Expression::Identifier(id) = &it.object
            && id.name == self.namespace
            && self.top_level(id).is_some()
        {
            self.found.insert(format!("{}.{}", self.namespace, it.property.name));
            return;
        }
        walk::walk_static_member_expression(self, it);
    }
    fn visit_identifier_reference(&mut self, it: &IdentifierReference<'a>) {
        if let Some(name) = self.top_level(it).filter(|n| *n != self.namespace) {
            self.found.insert(name.to_owned());
        }
    }
}

/// `Foo.prototype.bar` belongs to `Foo`, `g.foo.bar` to `g.foo`.
fn owner(expr: &Expression, namespace: &str) -> Option<String> {
    let mut path = vec![];
    let mut at = expr;
    loop {
        match at {
            Expression::Identifier(id) => {
                return Some(if id.name == namespace { format!("{namespace}.{}", path.last()?) } else { id.name.to_string() });
            }
            Expression::StaticMemberExpression(m) => {
                path.push(m.property.name.to_string());
                at = &m.object;
            }
            Expression::ComputedMemberExpression(m) => {
                path.push(String::new());
                at = &m.object;
            }
            _ => return None,
        }
    }
}
fn class_name(expr: &Expression, namespace: &str) -> Option<String> {
    match expr {
        Expression::StaticMemberExpression(m) if matches!(&m.object, Expression::Identifier(id) if id.name == namespace) => Some(format!("{namespace}.{}", m.property.name)),
        _ => owner(expr, namespace),
    }
}
fn target_owner(target: &AssignmentTarget, namespace: &str) -> Option<String> {
    match target {
        AssignmentTarget::AssignmentTargetIdentifier(id) => Some(id.name.to_string()),
        AssignmentTarget::StaticMemberExpression(m) => match &m.object {
            Expression::Identifier(id) if id.name == namespace => Some(format!("{namespace}.{}", m.property.name)),
            object => owner(object, namespace),
        },
        AssignmentTarget::ComputedMemberExpression(m) => owner(&m.object, namespace),
        _ => None,
    }
}

/// The function that builds a stream address: `function(url, name = "", value = "")` whose body makes
/// a URL object and sets `alr=yes` on it.
fn builds_stream_url(f: &Function) -> bool {
    let params = &f.params.items;
    if params.len() < 3 || params[0].initializer.is_some() || params[1].initializer.is_none() || params[2].initializer.is_none() {
        return false;
    }
    let Some(body) = &f.body else { return false };
    let (mut makes, mut sets) = (false, false);
    for s in &body.statements {
        let Statement::ExpressionStatement(s) = s else { continue };
        match &s.expression {
            Expression::AssignmentExpression(a) => makes |= matches!(&a.right, Expression::NewExpression(n) if n.callee.is_member_expression()),
            Expression::CallExpression(c) => {
                let text = |i: usize| matches!(c.arguments.get(i), Some(Argument::StringLiteral(s)) if s.value == ["alr", "yes"][i]);
                sets |= c.arguments.len() == 2 && text(0) && text(1);
            }
            _ => {}
        }
    }
    makes && sets
}

impl PlayerCode {
    /// Finds the code in a player script. Slow (about a second), so keep the result.
    pub fn extract(source: &str) -> Result<PlayerCode, String> {
        let allocator = Allocator::default();
        let parsed = Parser::new(&allocator, source, SourceType::script()).parse();
        if parsed.program.body.is_empty() {
            return Err("the player script could not be read".into());
        }
        let program = allocator.alloc(parsed.program);
        let wrapper = program.body.iter().find_map(|s| match s {
            Statement::ExpressionStatement(s) => match &s.expression {
                Expression::CallExpression(c) => match c.callee.get_inner_expression() {
                    Expression::FunctionExpression(f) => Some(f),
                    _ => None,
                },
                _ => None,
            },
            _ => None,
        });
        let wrapper = wrapper.ok_or("the player script has an unknown layout")?;
        let body = wrapper.body.as_ref().ok_or("the player script is empty")?;
        let namespace = match wrapper.params.items.first().map(|p| &p.pattern) {
            Some(BindingPattern::BindingIdentifier(id)) => id.name.to_string(),
            _ => "g".into(),
        };
        let semantic = SemanticBuilder::new().build(program).semantic;
        let scoping = semantic.scoping();
        let top = wrapper.scope_id();
        let needs = |visit: &dyn Fn(&mut Needs)| {
            let mut n = Needs { scoping, top, namespace: &namespace, found: HashSet::new() };
            visit(&mut n);
            n.found
        };

        // After `g.q = Foo.prototype`, `g.q.bar = …` belongs to `Foo`.
        let mut aliases: HashMap<String, String> = HashMap::new();
        let mut units: Vec<Unit> = vec![];
        let mut entry = None;
        for statement in &body.statements {
            match statement {
                Statement::VariableDeclaration(d) => {
                    for v in &d.declarations {
                        let BindingPattern::BindingIdentifier(id) = &v.id else { continue };
                        let Some(init) = &v.init else { continue };
                        if matches!(init, Expression::FunctionExpression(f) if builds_stream_url(f)) {
                            entry = Some(id.name.to_string());
                        }
                        units.push(Unit { span: v.span, kind: Kind::Declarator, owner: id.name.to_string(), needs: needs(&|n| n.visit_expression(init)) });
                    }
                }
                Statement::FunctionDeclaration(f) => {
                    let Some(id) = &f.id else { continue };
                    units.push(Unit { span: f.span, kind: Kind::Function, owner: id.name.to_string(), needs: needs(&|n| n.visit_function(f, oxc_semantic::ScopeFlags::Function)) });
                }
                Statement::ExpressionStatement(s) => {
                    let name = match &s.expression {
                        Expression::AssignmentExpression(a) => {
                            let mut name = target_owner(&a.left, &namespace);
                            if let (Some(n), Expression::StaticMemberExpression(m)) = (&name, &a.right)
                                && m.property.name == "prototype"
                                && let Some(class) = class_name(&m.object, &namespace)
                            {
                                aliases.insert(n.clone(), class);
                            }
                            if let Some(class) = name.as_ref().and_then(|n| aliases.get(n)) {
                                name = Some(class.clone());
                            }
                            if matches!(&a.right, Expression::FunctionExpression(f) if builds_stream_url(f)) {
                                entry = name.clone();
                            }
                            name
                        }
                        // `inherits(Child, Parent)` and the like belong to their first argument.
                        Expression::CallExpression(c) => c.arguments.first().and_then(|a| a.as_expression()).and_then(|e| owner(e, &namespace)),
                        _ => None,
                    };
                    let Some(name) = name else { continue };
                    units.push(Unit { span: statement.span(), kind: Kind::Statement, owner: name, needs: needs(&|n| n.visit_expression(&s.expression)) });
                }
                _ => {}
            }
        }
        let entry = entry.ok_or("the stream function was not found in the player script")?;

        let mut by_owner: HashMap<&str, Vec<usize>> = HashMap::new();
        for (i, unit) in units.iter().enumerate() {
            by_owner.entry(&unit.owner).or_default().push(i);
        }
        let mut keep = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut todo = vec![entry.as_str()];
        while let Some(name) = todo.pop() {
            if !seen.insert(name) {
                continue;
            }
            for &i in by_owner.get(name).into_iter().flatten() {
                if keep.insert(i) {
                    todo.extend(units[i].needs.iter().map(String::as_str));
                }
            }
        }

        // Each piece is on its own: one that wants a browser fails without stopping the rest.
        let mut script = format!("var entry;(function({namespace}){{\n");
        for &i in &keep {
            if units[i].kind == Kind::Declarator {
                script += &format!("var {};", units[i].owner);
            }
        }
        for &i in &keep {
            let text = units[i].span.source_text(source);
            match units[i].kind {
                Kind::Function => script += &format!("{text}\n"),
                _ => script += &format!("try{{{text}}}catch(e){{}}\n"),
            }
        }
        script += &format!("entry={entry};\n}})({{}});\n");

        let at = source.find("signatureTimestamp:").map(|i| i + 19).ok_or("the player script has no timestamp")?;
        let digits: String = source[at..].chars().skip_while(|c| !c.is_ascii_digit()).take_while(char::is_ascii_digit).collect();
        Ok(PlayerCode { signature_timestamp: digits.parse().map_err(|_| "the player script has no timestamp")?, script })
    }

    pub fn size(&self) -> usize {
        self.script.len()
    }
}

/// Mirrors what the page does: build the address, let each method run, read the values back.
const CALL: &str = r#"
function solve(n, sp, s) {
  const u = entry("https://sakura.googlevideo.com/videoplayback?expire=1234567890&n=" + encodeURIComponent(n), sp, s);
  for (const k of Object.getOwnPropertyNames(Object.getPrototypeOf(u)))
    if (!["constructor", "clone", "set", "get"].includes(k) && typeof u[k] === "function") u[k]();
  const read = (k) => { const v = k && u.get(k); return v ? decodeURIComponent(v) : ""; };
  return JSON.stringify([read("n"), read(sp)]);
}
"#;

/// A loaded piece of player code. Not `Send`: it lives on the thread that uses it.
pub struct Solver {
    context: Context,
}
impl Solver {
    pub fn new(code: &PlayerCode) -> Result<Solver, String> {
        let mut context = Context::default();
        context.runtime_limits_mut().set_loop_iteration_limit(20_000_000);
        for part in [code.script.as_str(), CALL] {
            context.eval(Source::from_bytes(part)).map_err(|e| format!("player code: {e}"))?;
        }
        Ok(Solver { context })
    }
    /// Returns the unscrambled `n` and signature.
    pub fn solve(&mut self, n: &str, sp: &str, s: &str) -> Result<(String, String), String> {
        let arg = |v: &str| serde_json::to_string(v).unwrap_or_default();
        let call = format!("solve({},{},{})", arg(n), arg(sp), arg(s));
        let out = self.context.eval(Source::from_bytes(&call)).map_err(|e| format!("player code: {e}"))?;
        let text = out.as_string().map(|s| s.to_std_string_escaped()).ok_or("player code: no result")?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }
}
