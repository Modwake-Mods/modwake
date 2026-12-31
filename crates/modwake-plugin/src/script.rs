use std::{path::Path, sync::Arc};

use modwake_core::ModMetadata;
use rhai::{Array, Dynamic, Engine, EvalAltResult, Map, Scope, AST};

use crate::{
    error::PluginError,
    permissions::{Access, Sandbox},
    tools::ToolSet,
};

const MAX_OPERATIONS: u64 = 1_000_000;
const MAX_CALL_LEVELS: usize = 32;
const MAX_STRING_SIZE: usize = 1 << 20;
const HOOK_ON_MOD_LOAD: &str = "on_mod_load";

/// A compiled plugin script. Rhai has no IO of its own, so the only things a
/// script can do are the functions registered below, each gated by the sandbox.
pub struct ScriptHost {
    ast: AST,
}

impl ScriptHost {
    pub fn compile(source: &str) -> Result<Self, PluginError> {
        let ast = base_engine()
            .compile(source)
            .map_err(|err| PluginError::Script(err.to_string()))?;
        Ok(Self { ast })
    }

    pub fn has_hook(&self, name: &str) -> bool {
        self.ast.iter_functions().any(|f| f.name == name)
    }

    /// Calls `on_mod_load(folder, dir)`. The hook returns a map that may set
    /// `name`, `version`, `author`, `description` and `icon`.
    pub fn on_mod_load(
        &self,
        folder: &str,
        mod_dir: &Path,
        sandbox: &Sandbox,
        tools: &ToolSet,
    ) -> Result<Option<ModMetadata>, PluginError> {
        if !self.has_hook(HOOK_ON_MOD_LOAD) {
            return Ok(None);
        }
        let engine = engine_with_host(sandbox, tools);
        let result: Dynamic = engine
            .call_fn(
                &mut Scope::new(),
                &self.ast,
                HOOK_ON_MOD_LOAD,
                (folder.to_owned(), mod_dir.to_string_lossy().into_owned()),
            )
            .map_err(|err| PluginError::Script(err.to_string()))?;

        Ok(result.try_cast::<Map>().map(|map| {
            let field = |key: &str| map.get(key).and_then(|v| v.clone().into_string().ok());
            ModMetadata {
                name: field("name"),
                version: field("version"),
                author: field("author"),
                description: field("description"),
                icon: field("icon"),
            }
        }))
    }

    /// Calls a check function named by the manifest, such as an
    /// `on_before_launch` step. The function receives the game folder and
    /// returns a warning, an array of warnings, `true`, or nothing.
    pub fn call_check(
        &self,
        name: &str,
        game_dir: &Path,
        sandbox: &Sandbox,
        tools: &ToolSet,
    ) -> Result<Vec<String>, PluginError> {
        if !self.has_hook(name) {
            return Err(PluginError::Script(format!("the script has no function {name:?}")));
        }
        let engine = engine_with_host(sandbox, tools);
        let result: Dynamic = engine
            .call_fn(
                &mut Scope::new(),
                &self.ast,
                name,
                (game_dir.to_string_lossy().into_owned(),),
            )
            .map_err(|err| PluginError::Script(err.to_string()))?;
        Ok(warnings(result))
    }
}

fn warnings(value: Dynamic) -> Vec<String> {
    if value.is_unit() || value.is_bool() {
        return Vec::new();
    }
    if value.is_array() {
        return value
            .cast::<Array>()
            .into_iter()
            .filter_map(|item| item.into_string().ok())
            .filter(|text| !text.trim().is_empty())
            .collect();
    }
    match value.into_string() {
        Ok(text) if !text.trim().is_empty() => vec![text],
        _ => Vec::new(),
    }
}

fn base_engine() -> Engine {
    let mut engine = Engine::new();
    engine.set_max_operations(MAX_OPERATIONS);
    engine.set_max_call_levels(MAX_CALL_LEVELS);
    engine.set_max_string_size(MAX_STRING_SIZE);
    engine.disable_symbol("eval");
    engine
}

fn engine_with_host(sandbox: &Sandbox, tools: &ToolSet) -> Engine {
    let mut engine = base_engine();
    let sandbox = Arc::new(sandbox.clone());

    let read_scope = Arc::clone(&sandbox);
    engine.register_fn(
        "read_text",
        move |path: String| -> Result<String, Box<EvalAltResult>> {
            let resolved = read_scope
                .check_path(Access::Read, Path::new(&path))
                .map_err(|err| err.to_string())?;
            std::fs::read_to_string(resolved).map_err(|err| err.to_string().into())
        },
    );

    let exists_scope = Arc::clone(&sandbox);
    engine.register_fn("file_exists", move |path: String| -> bool {
        exists_scope
            .check_path(Access::Read, Path::new(&path))
            .is_ok_and(|resolved| resolved.is_file())
    });

    let dir_scope = Arc::clone(&sandbox);
    engine.register_fn("dir_exists", move |path: String| -> bool {
        dir_scope
            .check_path(Access::Read, Path::new(&path))
            .is_ok_and(|resolved| resolved.is_dir())
    });

    let tools = tools.clone();
    engine.register_fn(
        "run_tool",
        move |id: String, args: Array| -> Result<String, Box<EvalAltResult>> {
            sandbox.check_tool(&id).map_err(|err| err.to_string())?;
            let args = args
                .into_iter()
                .map(|arg| arg.into_string())
                .collect::<Result<Vec<String>, _>>()
                .map_err(|kind| format!("tool arguments must be strings, got {kind}"))?;
            tools.run(&id, &args).map_err(|err| err.to_string().into())
        },
    );

    engine
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manifest::PermissionsSection;

    fn sandbox_for(dir: &Path) -> Sandbox {
        let section = PermissionsSection {
            read: vec!["{mod}".into()],
            ..PermissionsSection::default()
        };
        Sandbox::from_manifest(&section, &[("mod", dir)])
    }

    #[test]
    fn hook_reads_inside_the_mod_and_returns_metadata() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("info.txt"), "Cool Mod").unwrap();
        let host = ScriptHost::compile(
            r#"
            fn on_mod_load(folder, dir) {
                #{ name: read_text(dir + "/info.txt"), version: "2" }
            }
            "#,
        )
        .unwrap();

        let meta = host
            .on_mod_load("cool", dir.path(), &sandbox_for(dir.path()), &ToolSet::default())
            .unwrap()
            .unwrap();
        assert_eq!(meta.name.as_deref(), Some("Cool Mod"));
        assert_eq!(meta.version.as_deref(), Some("2"));
    }

    #[test]
    fn hook_cannot_read_outside_its_grant() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let script = format!(
            r#"fn on_mod_load(folder, dir) {{ #{{ name: read_text("{}") }} }}"#,
            outside.path().to_string_lossy().replace('\\', "/")
        );
        let host = ScriptHost::compile(&script).unwrap();

        let result = host.on_mod_load("x", dir.path(), &sandbox_for(dir.path()), &ToolSet::default());
        assert!(matches!(result, Err(PluginError::Script(_))));
    }

    #[test]
    fn runaway_scripts_are_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let host = ScriptHost::compile("fn on_mod_load(f, d) { loop {} }").unwrap();
        assert!(host
            .on_mod_load("x", dir.path(), &sandbox_for(dir.path()), &ToolSet::default())
            .is_err());
    }

    #[test]
    fn scripts_cannot_run_tools_without_a_grant() {
        let dir = tempfile::tempdir().unwrap();
        let host = ScriptHost::compile(
            r#"fn on_mod_load(f, d) { #{ name: run_tool("ktech", []) } }"#,
        )
        .unwrap();
        let result = host.on_mod_load("x", dir.path(), &sandbox_for(dir.path()), &ToolSet::default());
        assert!(matches!(result, Err(PluginError::Script(msg)) if msg.contains("not allowed")));
    }

    #[test]
    fn checks_return_warnings() {
        let dir = tempfile::tempdir().unwrap();
        let host = ScriptHost::compile(
            r#"
            fn one(game) { "careful" }
            fn many(game) { ["a", "", "b"] }
            fn none(game) { }
            "#,
        )
        .unwrap();
        let run = |name| {
            host.call_check(name, dir.path(), &Sandbox::default(), &ToolSet::default())
                .unwrap()
        };
        assert_eq!(run("one"), ["careful"]);
        assert_eq!(run("many"), ["a", "b"]);
        assert!(run("none").is_empty());
        assert!(host
            .call_check("missing", dir.path(), &Sandbox::default(), &ToolSet::default())
            .is_err());
    }

    #[test]
    fn missing_hook_is_not_an_error() {
        let host = ScriptHost::compile("fn other() { 1 }").unwrap();
        let dir = tempfile::tempdir().unwrap();
        let out = host
            .on_mod_load("x", dir.path(), &Sandbox::default(), &ToolSet::default())
            .unwrap();
        assert!(out.is_none());
    }
}
