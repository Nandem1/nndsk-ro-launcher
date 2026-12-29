//! Keeps the backend easy to change: lower layers must not learn about the ones above them.
//!
//! The rules are a short list of forbidden dependencies plus "no cycles between areas". An area is
//! a top-level module, or `tools::<feature>`. Only production code counts; tests may reach further.
//!
//! The scanner parses the source, so it understands grouped imports, renames, `super::`, inline
//! paths, macro arguments and re-exports. It does not see through trait objects or closures handed
//! down from above, which is the intended way for a lower layer to call back. It is a guardrail
//! over the source text, not a proof: it does not repeat the compiler's name resolution.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use proc_macro2::{TokenStream, TokenTree};
use syn::visit::{self, Visit};

type Module = Vec<String>;

/// `(layer, what it must not use, why)`.
const FORBIDDEN: &[(&str, &[&str], &str)] = &[
    (
        "platform",
        &[
            "host",
            "utils",
            "storage",
            "tools",
            "updater",
            "application",
            "api",
        ],
        "platform only talks to the operating system",
    ),
    (
        "models",
        &[
            "host",
            "utils",
            "storage",
            "tools",
            "updater",
            "application",
            "api",
        ],
        "models are plain data",
    ),
    (
        "host",
        &["utils", "storage", "tools", "updater", "application", "api"],
        "the host contract must not depend on the backend behind it",
    ),
    (
        "utils",
        &["storage", "tools", "updater", "application", "api"],
        "shared helpers must not know any feature",
    ),
    (
        "storage",
        &[
            "tools::installations",
            "tools::launcher",
            "tools::prefix",
            "tools::runner_sessions",
            "application",
            "api",
        ],
        "repositories store documents; they do not run operations",
    ),
    (
        "tools::prefix_store",
        &["tools::prefix", "tools::runner_sessions", "tools::runtime"],
        "locks and recovery must stay usable before sessions and provisioning exist",
    ),
    (
        "tools::runtime",
        &[
            "tools::prefix",
            "tools::runner_sessions",
            "tools::server_tools",
            "tools::installations",
            "tools::launcher",
        ],
        "runtime decides which runtime is wanted; it does not install or run it",
    ),
    (
        "tools::runner_sessions",
        &[
            "tools::prefix",
            "tools::server_tools",
            "tools::installations",
            "tools::launcher",
        ],
        "sessions supervise a prefix; provisioning uses sessions, not the reverse",
    ),
    (
        "tools",
        &["application", "api"],
        "features receive what they need as arguments",
    ),
    (
        "updater",
        &["application", "api"],
        "the updater receives what it needs as arguments",
    ),
    (
        "application",
        &["api"],
        "the application owns state; operations are built on top",
    ),
];

/// UI toolkits. A window belongs to a host crate.
const UI_CRATES: &[&str] = &["tauri", "gpui", "gtk", "wry", "tao", "webkit2gtk"];

#[derive(Default)]
struct Source {
    /// Every path mentioned by a production module, relative to that module.
    mentions: BTreeMap<Module, BTreeSet<Module>>,
    globs: BTreeMap<Module, BTreeSet<Module>>,
    /// Names a module imports, with the path they stand for.
    imports: BTreeMap<Module, BTreeMap<String, Module>>,
}

fn test_only(attrs: &[syn::Attribute]) -> bool {
    fn requires_test(tokens: TokenStream) -> bool {
        let tokens: Vec<_> = tokens.into_iter().collect();
        match tokens.as_slice() {
            [TokenTree::Ident(name)] => name == "test",
            [TokenTree::Ident(name), TokenTree::Group(group)] if name == "all" => {
                let conditions: Vec<_> = group.stream().into_iter().collect();
                conditions
                    .split(|token| matches!(token, TokenTree::Punct(p) if p.as_char() == ','))
                    .any(|condition| requires_test(condition.iter().cloned().collect()))
            }
            _ => false,
        }
    }
    attrs.iter().any(|attr| {
        // `#[test]`, `#[tokio::test]`
        let name = attr.path().segments.last();
        name.is_some_and(|name| name.ident == "test")
            || attr.path().is_ident("cfg")
                && attr
                    .meta
                    .require_list()
                    .is_ok_and(|list| requires_test(list.tokens.clone()))
    })
}

fn statement_attrs(statement: &syn::Stmt) -> &[syn::Attribute] {
    match statement {
        syn::Stmt::Local(s) => &s.attrs,
        syn::Stmt::Macro(s) => &s.attrs,
        syn::Stmt::Expr(expr, _) => match expr {
            syn::Expr::Assign(e) => &e.attrs,
            syn::Expr::Await(e) => &e.attrs,
            syn::Expr::Block(e) => &e.attrs,
            syn::Expr::Call(e) => &e.attrs,
            syn::Expr::If(e) => &e.attrs,
            syn::Expr::Macro(e) => &e.attrs,
            syn::Expr::MethodCall(e) => &e.attrs,
            syn::Expr::Return(e) => &e.attrs,
            syn::Expr::Try(e) => &e.attrs,
            _ => &[],
        },
        syn::Stmt::Item(_) => &[],
    }
}

struct Scanner<'a> {
    source: &'a mut Source,
    read: &'a dyn Fn(&Path) -> Option<String>,
    module: Module,
    /// Directory where `mod child;` of the current module is looked up.
    dir: PathBuf,
}

impl Scanner<'_> {
    fn mention(&mut self, path: Module) {
        self.source
            .mentions
            .entry(self.module.clone())
            .or_default()
            .insert(path);
    }

    fn use_tree(&mut self, prefix: &Module, tree: &syn::UseTree) {
        let mut path = prefix.clone();
        match tree {
            syn::UseTree::Path(next) => {
                path.push(next.ident.to_string());
                self.use_tree(&path, &next.tree);
            }
            syn::UseTree::Group(group) => {
                for item in &group.items {
                    self.use_tree(prefix, item);
                }
            }
            syn::UseTree::Glob(_) => {
                self.source
                    .globs
                    .entry(self.module.clone())
                    .or_default()
                    .insert(path);
            }
            syn::UseTree::Name(name) => {
                if name.ident != "self" {
                    path.push(name.ident.to_string());
                }
                self.import(path.last().cloned(), path);
            }
            syn::UseTree::Rename(rename) => {
                if rename.ident != "self" {
                    path.push(rename.ident.to_string());
                }
                self.import(Some(rename.rename.to_string()), path);
            }
        }
    }

    fn import(&mut self, name: Option<String>, path: Module) {
        if let Some(name) = name {
            self.source
                .imports
                .entry(self.module.clone())
                .or_default()
                .insert(name, path.clone());
        }
        self.mention(path);
    }

    /// Macro arguments are not parsed by `syn`; collect `a::b::c` sequences from their tokens.
    fn tokens(&mut self, tokens: TokenStream) {
        let mut path = Module::new();
        let mut colons = 0;
        for token in tokens {
            match token {
                TokenTree::Punct(p) if p.as_char() == ':' => colons += 1,
                TokenTree::Ident(ident) => {
                    if colons != 2 && !path.is_empty() {
                        self.mention(std::mem::take(&mut path));
                    }
                    path.push(ident.to_string());
                    colons = 0;
                }
                other => {
                    if !path.is_empty() {
                        self.mention(std::mem::take(&mut path));
                    }
                    colons = 0;
                    if let TokenTree::Group(group) = other {
                        self.tokens(group.stream());
                    }
                }
            }
        }
        if !path.is_empty() {
            self.mention(path);
        }
    }

    fn file(&mut self, path: &Path) {
        let text = (self.read)(path).unwrap_or_else(|| panic!("cannot read {}", path.display()));
        let file =
            syn::parse_file(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        self.source.mentions.entry(self.module.clone()).or_default();
        self.visit_file(&file);
    }
}

impl<'ast> Visit<'ast> for Scanner<'_> {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        let attrs = match item {
            syn::Item::Const(i) => &i.attrs,
            syn::Item::Enum(i) => &i.attrs,
            syn::Item::Fn(i) => &i.attrs,
            syn::Item::Impl(i) => &i.attrs,
            syn::Item::Macro(i) => &i.attrs,
            syn::Item::Mod(i) => &i.attrs,
            syn::Item::Static(i) => &i.attrs,
            syn::Item::Struct(i) => &i.attrs,
            syn::Item::Trait(i) => &i.attrs,
            syn::Item::Type(i) => &i.attrs,
            syn::Item::Use(i) => &i.attrs,
            _ => return visit::visit_item(self, item),
        };
        if !test_only(attrs) {
            visit::visit_item(self, item);
        }
    }

    fn visit_stmt(&mut self, statement: &'ast syn::Stmt) {
        if !test_only(statement_attrs(statement)) {
            visit::visit_stmt(self, statement);
        }
    }

    fn visit_pat_type(&mut self, argument: &'ast syn::PatType) {
        if !test_only(&argument.attrs) {
            visit::visit_pat_type(self, argument);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_only(&item.attrs) {
            visit::visit_impl_item_fn(self, item);
        }
    }

    fn visit_field(&mut self, field: &'ast syn::Field) {
        if !test_only(&field.attrs) {
            visit::visit_field(self, field);
        }
    }

    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        assert!(
            !item.attrs.iter().any(|attr| attr.path().is_ident("path")),
            "#[path] modules are not supported by the architecture check"
        );
        let name = item.ident.to_string();
        let parent_dir = self.dir.clone();
        self.module.push(name.clone());
        self.dir.push(&name);
        if item.content.is_some() {
            self.source.mentions.entry(self.module.clone()).or_default();
            visit::visit_item_mod(self, item);
        } else {
            let flat = parent_dir.join(format!("{name}.rs"));
            let nested = self.dir.join("mod.rs");
            let path = if (self.read)(&flat).is_some() {
                flat
            } else {
                nested
            };
            self.file(&path);
        }
        self.dir = parent_dir;
        self.module.pop();
    }

    fn visit_item_use(&mut self, item: &'ast syn::ItemUse) {
        self.use_tree(&Module::new(), &item.tree);
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        self.mention(path.segments.iter().map(|s| s.ident.to_string()).collect());
        visit::visit_path(self, path);
    }

    fn visit_macro(&mut self, mac: &'ast syn::Macro) {
        self.tokens(mac.tokens.clone());
        visit::visit_macro(self, mac);
    }
}

impl Source {
    fn load(read: &dyn Fn(&Path) -> Option<String>) -> Self {
        let mut source = Source::default();
        Scanner {
            source: &mut source,
            read,
            module: Module::new(),
            dir: PathBuf::new(),
        }
        .file(Path::new("lib.rs"));
        source
    }

    /// Absolute path inside the crate, before following re-exports. `None` for other crates.
    fn absolute(&self, module: &[String], path: &[String]) -> Option<Module> {
        let mut base = module.to_vec();
        let mut rest = path;
        match rest.first()?.as_str() {
            "crate" => {
                base.clear();
                rest = &rest[1..];
            }
            "self" => rest = &rest[1..],
            "super" => {
                while rest.first().is_some_and(|segment| segment == "super") {
                    base.pop();
                    rest = &rest[1..];
                }
            }
            first => {
                let mut child = base.clone();
                child.push(first.to_string());
                // `use async_trait::async_trait` names the other crate, not the import it creates.
                let imported = self
                    .imports
                    .get(&base)
                    .and_then(|names| names.get(first))
                    .is_some_and(|path| path[0] != first);
                if !imported && !self.mentions.contains_key(&child) {
                    return None;
                }
            }
        }
        base.extend(rest.iter().cloned());
        Some(base)
    }

    /// Every place a mention goes through: the path as written and what each re-export stands for.
    fn resolve(&self, module: &[String], path: &[String]) -> Vec<Module> {
        let mut found = Vec::new();
        let mut next = self.absolute(module, path);
        while let Some(target) = next.take() {
            assert!(found.len() < 16, "endless re-export: {target:?}");
            if found.contains(&target) {
                break;
            }
            next = (0..target.len()).find_map(|at| {
                // In `use session::session` the module keeps its name; only the item is imported.
                if self.mentions.contains_key(&target[..=at]) {
                    return None;
                }
                let (owner, tail) = target.split_at(at);
                let stands_for = self.imports.get(owner)?.get(&tail[0])?;
                let mut replaced = stands_for.clone();
                replaced.extend(tail[1..].iter().cloned());
                self.absolute(owner, &replaced)
                    .filter(|resolved| *resolved != target)
            });
            found.push(target);
        }
        found
    }

    /// Production dependencies as `(from, to)`, both absolute.
    fn dependencies(&self) -> BTreeSet<(Module, Module)> {
        let mut found = BTreeSet::new();
        for (module, paths) in &self.mentions {
            for path in paths {
                // The first hop through a private import is this module's own line, not a dependency.
                for target in self.resolve(module, path) {
                    if !target.starts_with(module) {
                        found.insert((module.clone(), target));
                    }
                }
            }
        }
        for (module, paths) in &self.globs {
            for path in paths {
                for target in self.resolve(module, path) {
                    // A glob also brings in whatever the target re-exports.
                    for name in self.imports.get(&target).into_iter().flatten() {
                        for origin in self.resolve(&target, name.1) {
                            if !module.starts_with(&target) {
                                found.insert((module.clone(), origin));
                            }
                        }
                    }
                    if !target.starts_with(module) {
                        found.insert((module.clone(), target));
                    }
                }
            }
        }
        found
    }
}

fn within(path: &[String], layer: &str) -> bool {
    let layer: Vec<_> = layer.split("::").collect();
    path.len() >= layer.len() && layer.iter().zip(path).all(|(a, b)| a == b)
}

fn violations(source: &Source) -> Vec<String> {
    let mut found = Vec::new();
    for (module, paths) in &source.globs {
        for target in paths.iter().flat_map(|path| source.resolve(module, path)) {
            if target.is_empty() || target == ["tools"] {
                found.push(format!(
                    "{} imports every area of `{}` with a glob: name the ones it uses",
                    module.join("::"),
                    if target.is_empty() { "crate" } else { "tools" },
                ));
            }
        }
    }
    for (from, to) in source.dependencies() {
        for (layer, forbidden, why) in FORBIDDEN {
            if within(&from, layer) && forbidden.iter().any(|target| within(&to, target)) {
                found.push(format!("{} uses {}: {why}", from.join("::"), to.join("::")));
            }
        }
    }
    found
}

fn area(source: &Source, path: &[String]) -> Option<String> {
    let depth = match path.first()?.as_str() {
        "tools" => 2,
        _ => 1,
    };
    let area = path.get(..depth)?;
    // `crate::init_diagnostics` and `tools::Foo` are items, not areas.
    source.mentions.contains_key(area).then(|| area.join("::"))
}

fn cycle(source: &Source) -> Option<Vec<String>> {
    let mut graph = BTreeMap::<String, BTreeSet<String>>::new();
    for (from, to) in source.dependencies() {
        if let (Some(from), Some(to)) = (area(source, &from), area(source, &to)) {
            if from != to {
                graph.entry(from).or_default().insert(to);
            }
        }
    }
    fn walk(
        graph: &BTreeMap<String, BTreeSet<String>>,
        at: &str,
        trail: &mut Vec<String>,
        done: &mut BTreeSet<String>,
    ) -> Option<Vec<String>> {
        if let Some(start) = trail.iter().position(|seen| seen == at) {
            let mut cycle = trail[start..].to_vec();
            cycle.push(at.to_string());
            return Some(cycle);
        }
        if done.contains(at) {
            return None;
        }
        trail.push(at.to_string());
        for next in graph.get(at).into_iter().flatten() {
            if let Some(cycle) = walk(graph, next, trail, done) {
                return Some(cycle);
            }
        }
        trail.pop();
        done.insert(at.to_string());
        None
    }
    let mut done = BTreeSet::new();
    graph
        .keys()
        .find_map(|start| walk(&graph, start, &mut Vec::new(), &mut done))
}

fn backend() -> Source {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    Source::load(&|path| std::fs::read_to_string(root.join(path)).ok())
}

#[test]
fn lower_layers_do_not_depend_on_higher_ones() {
    let source = backend();
    assert!(source.mentions.len() > 60, "the scan missed most modules");
    for (layer, forbidden, _) in FORBIDDEN {
        for name in std::iter::once(layer).chain(*forbidden) {
            let path: Module = name.split("::").map(str::to_string).collect();
            assert!(
                source.mentions.contains_key(&path),
                "rule names a module that does not exist: {name}"
            );
        }
    }
    let found = violations(&source);
    assert!(found.is_empty(), "{}", found.join("\n"));
}

#[test]
fn areas_have_no_cycles() {
    if let Some(cycle) = cycle(&backend()) {
        panic!("dependency cycle: {}", cycle.join(" -> "));
    }
}

/// Packages a manifest depends on, by their real name, for every target and dependency kind.
fn packages(manifest: &str) -> Vec<String> {
    let manifest: toml::Table = manifest.parse().unwrap();
    let targets = manifest.get("target").and_then(toml::Value::as_table);
    std::iter::once(&manifest)
        .chain(
            targets
                .into_iter()
                .flat_map(|targets| targets.values().filter_map(toml::Value::as_table)),
        )
        .flat_map(|scope| {
            ["dependencies", "build-dependencies", "dev-dependencies"]
                .into_iter()
                .filter_map(|kind| scope.get(kind)?.as_table())
        })
        .flatten()
        .map(|(name, spec)| {
            spec.get("package")
                .and_then(toml::Value::as_str)
                .unwrap_or(name)
                .to_string()
        })
        .collect()
}

fn ui_packages(manifest: &str) -> Vec<String> {
    packages(manifest)
        .into_iter()
        .filter(|name| {
            UI_CRATES
                .iter()
                .any(|ui| name == ui || name.starts_with(&format!("{ui}-")))
        })
        .collect()
}

#[test]
fn backend_does_not_depend_on_a_ui_toolkit() {
    let manifest = include_str!("../Cargo.toml");
    assert!(packages(manifest).contains(&"tokio".to_string()));
    let found = ui_packages(manifest);
    assert!(found.is_empty(), "UI crates in the backend: {found:?}");
}

/// Checks of the scanner itself: each way of writing a forbidden dependency must be caught.
mod scanner {
    use super::*;

    fn source(utils: &str) -> Source {
        let lib = "mod api; mod application; mod host; mod models; mod tools; mod utils;";
        let files = BTreeMap::from([
            ("lib.rs", lib.to_string()),
            ("api.rs", String::new()),
            ("application.rs", "pub struct Application;".into()),
            ("host.rs", String::new()),
            // Allowed for `utils`, but it re-exports something that is not.
            ("models.rs", "pub use crate::tools::launcher::Plan;".into()),
            ("tools/mod.rs", "pub mod launcher;".into()),
            ("tools/launcher.rs", "pub struct Plan;".into()),
            ("utils/mod.rs", format!("mod inner; {utils}")),
            ("utils/inner.rs", String::new()),
        ]);
        Source::load(&|path| files.get(path.to_str()?).cloned())
    }

    fn caught(utils: &str) -> bool {
        violations(&source(utils))
            .iter()
            .any(|violation| violation.starts_with("utils"))
    }

    #[test]
    fn catches_every_spelling() {
        for code in [
            "use crate::tools::launcher::Plan;",
            "use crate::{host, tools::{launcher::{self, Plan}}};",
            "use crate::tools as features; fn f(_: features::launcher::Plan) {}",
            "use super::tools::launcher::Plan;",
            "fn f() -> crate::tools::launcher::Plan { todo!() }",
            "fn f() { use crate::tools::launcher::Plan; }",
            "mod deep { fn f(_: super::super::tools::launcher::Plan) {} }",
            "fn f() { println!(\"{}\", crate::tools::launcher::NAME); }",
            "use crate::models::Plan;",
            "use crate::models::*;",
            "use crate::*; fn f(_: tools::launcher::Plan) {}",
            "use crate::tools::*; fn f(_: launcher::Plan) {}",
            "use super::*;",
            "#[cfg(any(test, unix))] use crate::tools::launcher::Plan;",
            "#[cfg(not(test))] use crate::tools::launcher::Plan;",
        ] {
            assert!(caught(code), "not caught: {code}");
        }
    }

    #[test]
    fn ignores_tests_and_unrelated_names() {
        for code in [
            "",
            "#[cfg(test)] mod tests { use crate::tools::launcher::Plan; }",
            "#[cfg(test)] use crate::tools::launcher::Plan;",
            "#[cfg(all(test, unix))] use crate::tools::launcher::Plan;",
            "use tools::launcher::Plan;",
            "fn f() { #[cfg(test)] crate::tools::launcher::hook(); }",
            "fn f() { #[cfg(test)] let _ = crate::tools::launcher::hook(); }",
            "fn f(#[cfg(test)] _: crate::tools::launcher::Plan) {}",
            "#[tokio::test] async fn f() { crate::tools::launcher::hook(); }",
            "// crate::tools::launcher\nconst NAME: &str = \"crate::tools::launcher\";",
            "use inner::Thing; use crate::host::Adapter;",
        ] {
            assert!(!caught(code), "wrongly reported: {code}");
        }
    }

    #[test]
    fn finds_ui_packages_however_they_are_declared() {
        for manifest in [
            "[dependencies]\ntauri = \"2\"",
            "[dependencies]\n  tauri-plugin-dialog = \"2\"",
            "[dependencies.gpui]\nversion = \"0.3\"",
            "[dependencies]\ndesktop = { package = \"tauri\", version = \"2\" }",
            "[target.'cfg(unix)'.dependencies]\ngtk = \"0.18\"",
        ] {
            assert_eq!(ui_packages(manifest).len(), 1, "{manifest}");
        }
        assert!(ui_packages("[features]\ntauri-compat = []").is_empty());
    }

    #[test]
    fn an_item_named_like_its_module_is_not_expanded_forever() {
        assert!(!caught("use inner::inner; fn f() { inner::run(); }"));
        assert!(!caught("use other::other; fn f() { other::run(); }"));
    }

    #[test]
    fn finds_cycles_between_areas() {
        assert!(cycle(&source("use crate::models::Plan;")).is_none());
        let files = BTreeMap::from([
            ("lib.rs", "mod a; mod b;"),
            ("a.rs", "use crate::b::B;"),
            ("b.rs", "fn f(_: super::a::A) {}"),
        ]);
        let looped = Source::load(&|path| files.get(path.to_str()?).map(|s| s.to_string()));
        assert_eq!(cycle(&looped).unwrap().join(" "), "a b a");
    }
}
