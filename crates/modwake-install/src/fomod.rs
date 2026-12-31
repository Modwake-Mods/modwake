//! Native support for FOMOD XML installers (`fomod/ModuleConfig.xml`).
//!
//! Only the declarative XML format is supported. Installers that ship a C#
//! script instead run arbitrary code and are refused.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Component, Path, PathBuf},
};

use modwake_core::{
    FomodChoice, FomodCondition, FomodFlag, FomodGroup, FomodGroupKind, FomodOperator,
    FomodOption, FomodOptionKind, FomodPattern, FomodStep, FomodWizard,
};

use crate::{
    archive::install_dir,
    error::InstallError,
    xml::{self, Element},
};

const FOMOD_DIR: &str = "fomod";
const CONFIG_FILE: &str = "moduleconfig.xml";
const SCRIPT_FILE: &str = "script.cs";
const SEARCH_DEPTH: usize = 3;
const MAX_CONFIG_BYTES: u64 = 16 * 1024 * 1024;

/// Where a FOMOD package was found inside an extracted archive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FomodLocation {
    /// The folder that holds `fomod/`. Every source path is relative to it.
    pub root: PathBuf,
    pub config: Option<PathBuf>,
    pub script: Option<PathBuf>,
}

/// Looks for a `fomod` folder near the top of `staged`.
pub fn find_fomod(staged: &Path) -> Option<FomodLocation> {
    let mut queue = vec![(staged.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = queue.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut subdirs = Vec::new();
        for entry in entries.filter_map(Result::ok) {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            if entry.file_name().to_string_lossy().eq_ignore_ascii_case(FOMOD_DIR) {
                let config = find_file(&path, CONFIG_FILE);
                let script = find_file(&path, SCRIPT_FILE);
                if config.is_some() || script.is_some() {
                    return Some(FomodLocation {
                        root: dir,
                        config,
                        script,
                    });
                }
            } else if depth < SEARCH_DEPTH {
                subdirs.push((path, depth + 1));
            }
        }
        queue.extend(subdirs);
    }
    None
}

fn find_file(dir: &Path, name: &str) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .find(|entry| entry.file_name().to_string_lossy().eq_ignore_ascii_case(name))
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
}

/// Answers `fileDependency` checks against the game's data folder.
#[derive(Debug, Clone, Default)]
pub struct FileCheck {
    pub data_dir: Option<PathBuf>,
    /// Active plugin names, lowercase. `None` when the game has no plugin list.
    pub active_plugins: Option<Vec<String>>,
}

impl FileCheck {
    fn state_matches(&self, file: &str, state: &str) -> bool {
        let exists = self
            .data_dir
            .as_ref()
            .and_then(|dir| safe_relative(file).map(|rel| dir.join(rel)))
            .is_some_and(|path| path.exists());
        let active = exists
            && self.active_plugins.as_ref().is_none_or(|active| {
                let name = file.rsplit(['/', '\\']).next().unwrap_or(file);
                active.contains(&name.to_ascii_lowercase())
            });
        match state.to_ascii_lowercase().as_str() {
            "missing" => !exists,
            "inactive" => exists && !active,
            _ => active,
        }
    }
}

#[derive(Debug, Clone)]
struct FileInstall {
    source: String,
    destination: Option<String>,
    folder: bool,
    priority: i64,
    always: bool,
    if_usable: bool,
}

/// A parsed installer, ready to show and to run.
#[derive(Debug, Clone)]
pub struct FomodInstaller {
    pub root: PathBuf,
    pub wizard: FomodWizard,
    required: Vec<FileInstall>,
    /// Files of each option, indexed like `wizard.steps[s].groups[g].options[o]`.
    option_files: Vec<Vec<Vec<Vec<FileInstall>>>>,
    conditional: Vec<(FomodCondition, Vec<FileInstall>)>,
}

impl FomodInstaller {
    /// Reads the package found by [`find_fomod`].
    pub fn load(
        location: &FomodLocation,
        session: String,
        fallback_name: &str,
        check: &FileCheck,
    ) -> Result<Self, InstallError> {
        let Some(config_path) = &location.config else {
            return Err(InstallError::ScriptedInstaller);
        };
        let size = fs::metadata(config_path)
            .map_err(|err| InstallError::io(config_path, err))?
            .len();
        if size > MAX_CONFIG_BYTES {
            return Err(InstallError::Fomod("ModuleConfig.xml is too large".into()));
        }
        let bytes = fs::read(config_path).map_err(|err| InstallError::io(config_path, err))?;
        let root_element = xml::parse(&xml::decode(&bytes)).map_err(InstallError::Fomod)?;
        Ok(parse_config(&root_element, &location.root, session, fallback_name, check))
    }

    /// Copies the files picked by `choices` into `dest`.
    pub fn install(&self, choices: &[FomodChoice], dest: &Path) -> Result<(), InstallError> {
        let files = self.resolve(choices);
        fs::create_dir_all(dest).map_err(|err| InstallError::io(dest, err))?;
        for file in files {
            copy_entry(&self.root, &file, dest)?;
        }
        Ok(())
    }

    /// The files to install for `choices`, in the order they must be copied.
    fn resolve(&self, choices: &[FomodChoice]) -> Vec<FileInstall> {
        let selected: HashSet<(u32, u32, u32)> = choices
            .iter()
            .map(|choice| (choice.step, choice.group, choice.option))
            .collect();
        let mut flags: HashMap<String, String> = HashMap::new();
        let mut files: Vec<FileInstall> = self.required.clone();

        for (s, step) in self.wizard.steps.iter().enumerate() {
            if !step.visible.as_ref().is_none_or(|cond| evaluate(cond, &flags)) {
                continue;
            }
            for (g, group) in step.groups.iter().enumerate() {
                for (o, option) in group.options.iter().enumerate() {
                    let kind = option_kind(option, &flags);
                    let picked = kind != FomodOptionKind::NotUsable
                        && (kind == FomodOptionKind::Required
                            || group.kind == FomodGroupKind::SelectAll
                            || selected.contains(&(index(s), index(g), index(o))));
                    let option_files = &self.option_files[s][g][o];
                    if picked {
                        for flag in &option.flags {
                            flags.insert(flag.name.clone(), flag.value.clone());
                        }
                        files.extend(option_files.iter().cloned());
                    } else {
                        files.extend(
                            option_files
                                .iter()
                                .filter(|file| {
                                    file.always
                                        || (file.if_usable && kind != FomodOptionKind::NotUsable)
                                })
                                .cloned(),
                        );
                    }
                }
            }
        }

        for (condition, conditional) in &self.conditional {
            if evaluate(condition, &flags) {
                files.extend(conditional.iter().cloned());
            }
        }
        // Higher priority is copied later so it overwrites.
        files.sort_by_key(|file| file.priority);
        files
    }
}

fn index(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// Evaluates a condition against the flags set so far.
pub fn evaluate(condition: &FomodCondition, flags: &HashMap<String, String>) -> bool {
    let mut results = condition
        .fixed
        .iter()
        .copied()
        .chain(condition.flags.iter().map(|flag| {
            flags
                .get(&flag.name)
                .map_or(flag.value.is_empty(), |value| *value == flag.value)
        }))
        .chain(condition.nested.iter().map(|nested| evaluate(nested, flags)));
    match condition.op {
        FomodOperator::And => results.all(|ok| ok),
        FomodOperator::Or => results.any(|ok| ok),
    }
}

fn option_kind(option: &FomodOption, flags: &HashMap<String, String>) -> FomodOptionKind {
    option
        .patterns
        .iter()
        .find(|pattern| evaluate(&pattern.condition, flags))
        .map_or(option.kind, |pattern| pattern.kind)
}

fn parse_config(
    root: &Element,
    package: &Path,
    session: String,
    fallback_name: &str,
    check: &FileCheck,
) -> FomodInstaller {
    let name = root
        .child("moduleName")
        .map(|el| el.trimmed_text().to_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| fallback_name.to_owned());
    let image = root
        .child("moduleImage")
        .and_then(|el| el.attr("path"))
        .and_then(|path| image_path(package, path));
    let required = root
        .child("requiredInstallFiles")
        .map(parse_files)
        .unwrap_or_default();

    let mut steps = Vec::new();
    let mut option_files = Vec::new();
    if let Some(install_steps) = root.child("installSteps") {
        for step_el in ordered(install_steps, "installStep", "name") {
            let mut groups = Vec::new();
            let mut group_files = Vec::new();
            if let Some(container) = step_el.child("optionalFileGroups") {
                for group_el in ordered(container, "group", "name") {
                    let (group, files) = parse_group(group_el, package, check);
                    groups.push(group);
                    group_files.push(files);
                }
            }
            steps.push(FomodStep {
                name: step_el.attr("name").unwrap_or("Options").to_owned(),
                visible: step_el.child("visible").map(|el| parse_visible(el, check)),
                groups,
            });
            option_files.push(group_files);
        }
    }

    let mut conditional = Vec::new();
    if let Some(patterns) = root
        .child("conditionalFileInstalls")
        .and_then(|el| el.child("patterns"))
    {
        for pattern in patterns.children_named("pattern") {
            let condition = pattern
                .child("dependencies")
                .map_or_else(always_true, |el| parse_condition(el, check));
            let files = pattern.child("files").map(parse_files).unwrap_or_default();
            conditional.push((condition, files));
        }
    }

    FomodInstaller {
        root: package.to_path_buf(),
        wizard: FomodWizard {
            session,
            name,
            image,
            steps,
            preset: Vec::new(),
        },
        required,
        option_files,
        conditional,
    }
}

fn parse_group(
    el: &Element,
    package: &Path,
    check: &FileCheck,
) -> (FomodGroup, Vec<Vec<FileInstall>>) {
    let kind = match el.attr("type").unwrap_or("").to_ascii_lowercase().as_str() {
        "selectexactlyone" => FomodGroupKind::SelectExactlyOne,
        "selectatmostone" => FomodGroupKind::SelectAtMostOne,
        "selectatleastone" => FomodGroupKind::SelectAtLeastOne,
        "selectall" => FomodGroupKind::SelectAll,
        _ => FomodGroupKind::SelectAny,
    };
    let mut options = Vec::new();
    let mut files = Vec::new();
    if let Some(plugins) = el.child("plugins") {
        for plugin in ordered(plugins, "plugin", "name") {
            let (default_kind, patterns) = plugin
                .child("typeDescriptor")
                .map(|desc| parse_type_descriptor(desc, check))
                .unwrap_or((FomodOptionKind::Optional, Vec::new()));
            let flags = plugin
                .child("conditionFlags")
                .map(|el| {
                    el.children_named("flag")
                        .map(|flag| FomodFlag {
                            name: flag.attr("name").unwrap_or("").to_owned(),
                            value: flag.trimmed_text().to_owned(),
                        })
                        .collect()
                })
                .unwrap_or_default();
            options.push(FomodOption {
                name: plugin.attr("name").unwrap_or("Option").to_owned(),
                description: plugin
                    .child("description")
                    .map(|el| el.trimmed_text().to_owned())
                    .filter(|text| !text.is_empty()),
                image: plugin
                    .child("image")
                    .and_then(|el| el.attr("path"))
                    .and_then(|path| image_path(package, path)),
                kind: default_kind,
                patterns,
                flags,
            });
            files.push(plugin.child("files").map(parse_files).unwrap_or_default());
        }
    }
    (
        FomodGroup {
            name: el.attr("name").unwrap_or("").to_owned(),
            kind,
            options,
        },
        files,
    )
}

fn parse_type_descriptor(
    el: &Element,
    check: &FileCheck,
) -> (FomodOptionKind, Vec<FomodPattern>) {
    if let Some(kind) = el.child("type").and_then(|t| t.attr("name")) {
        return (parse_kind(kind), Vec::new());
    }
    let Some(dynamic) = el.child("dependencyType") else {
        return (FomodOptionKind::Optional, Vec::new());
    };
    let default_kind = dynamic
        .child("defaultType")
        .and_then(|t| t.attr("name"))
        .map_or(FomodOptionKind::Optional, parse_kind);
    let patterns = dynamic
        .child("patterns")
        .map(|patterns| {
            patterns
                .children_named("pattern")
                .map(|pattern| FomodPattern {
                    condition: pattern
                        .child("dependencies")
                        .map_or_else(always_true, |deps| parse_condition(deps, check)),
                    kind: pattern
                        .child("type")
                        .and_then(|t| t.attr("name"))
                        .map_or(default_kind, parse_kind),
                })
                .collect()
        })
        .unwrap_or_default();
    (default_kind, patterns)
}

fn parse_kind(name: &str) -> FomodOptionKind {
    match name.to_ascii_lowercase().as_str() {
        "required" => FomodOptionKind::Required,
        "recommended" => FomodOptionKind::Recommended,
        "notusable" => FomodOptionKind::NotUsable,
        "couldbeusable" => FomodOptionKind::CouldBeUsable,
        _ => FomodOptionKind::Optional,
    }
}

fn always_true() -> FomodCondition {
    FomodCondition {
        op: FomodOperator::And,
        flags: Vec::new(),
        fixed: Vec::new(),
        nested: Vec::new(),
    }
}

/// `<visible>` holds a `<dependencies>` element, or its children directly in older files.
fn parse_visible(el: &Element, check: &FileCheck) -> FomodCondition {
    match el.child("dependencies") {
        Some(deps) if el.children.len() == 1 => parse_condition(deps, check),
        _ => parse_condition(el, check),
    }
}

fn parse_condition(el: &Element, check: &FileCheck) -> FomodCondition {
    let op = match el.attr("operator") {
        Some(op) if op.eq_ignore_ascii_case("or") => FomodOperator::Or,
        _ => FomodOperator::And,
    };
    let mut condition = FomodCondition {
        op,
        ..always_true()
    };
    for child in &el.children {
        match child.name.to_ascii_lowercase().as_str() {
            "flagdependency" => condition.flags.push(FomodFlag {
                name: child.attr("flag").unwrap_or("").to_owned(),
                value: child.attr("value").unwrap_or("").to_owned(),
            }),
            "filedependency" => condition.fixed.push(check.state_matches(
                child.attr("file").unwrap_or(""),
                child.attr("state").unwrap_or("Active"),
            )),
            "dependencies" => condition.nested.push(parse_condition(child, check)),
            // Game, script extender and mod manager version checks are assumed to pass.
            _ => condition.fixed.push(true),
        }
    }
    condition
}

fn parse_files(el: &Element) -> Vec<FileInstall> {
    el.children
        .iter()
        .filter_map(|child| {
            let folder = match child.name.to_ascii_lowercase().as_str() {
                "file" => false,
                "folder" => true,
                _ => return None,
            };
            let flag = |name: &str| child.attr(name).is_some_and(|v| v.eq_ignore_ascii_case("true"));
            Some(FileInstall {
                source: child.attr("source")?.to_owned(),
                destination: child.attr("destination").map(str::to_owned),
                folder,
                priority: child
                    .attr("priority")
                    .and_then(|p| p.trim().parse().ok())
                    .unwrap_or(0),
                always: flag("alwaysInstall"),
                if_usable: flag("installIfUsable"),
            })
        })
        .collect()
}

/// Children named `item` of `container`, sorted as its `order` attribute says.
fn ordered<'a>(container: &'a Element, item: &'a str, key: &str) -> Vec<&'a Element> {
    let mut items: Vec<&Element> = container.children_named(item).collect();
    match container.attr("order").unwrap_or("Ascending").to_ascii_lowercase().as_str() {
        "explicit" => {}
        "descending" => items.sort_by(|a, b| {
            b.attr(key)
                .unwrap_or("")
                .to_lowercase()
                .cmp(&a.attr(key).unwrap_or("").to_lowercase())
        }),
        _ => items.sort_by(|a, b| {
            a.attr(key)
                .unwrap_or("")
                .to_lowercase()
                .cmp(&b.attr(key).unwrap_or("").to_lowercase())
        }),
    }
    items
}

fn image_path(package: &Path, relative: &str) -> Option<String> {
    let path = package.join(safe_relative(relative)?);
    path.is_file().then(|| path.to_string_lossy().into_owned())
}

/// A relative path from a FOMOD file, with `\` normalised and `..` refused.
fn safe_relative(raw: &str) -> Option<PathBuf> {
    let normalized = raw.trim().replace('\\', "/");
    let mut clean = PathBuf::new();
    for part in Path::new(&normalized).components() {
        match part {
            Component::Normal(piece) => clean.push(piece),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(clean)
}

fn copy_entry(root: &Path, file: &FileInstall, dest: &Path) -> Result<(), InstallError> {
    let unsafe_path = || InstallError::UnsafePath(file.source.clone());
    let source_rel = safe_relative(&file.source).ok_or_else(unsafe_path)?;
    let source = root.join(&source_rel);
    if !source.exists() {
        // Installers often list optional files that are not shipped. Skip them.
        return Ok(());
    }
    let destination = file.destination.as_deref().unwrap_or(&file.source);
    let dest_rel = safe_relative(destination)
        .ok_or_else(|| InstallError::UnsafePath(destination.to_owned()))?;

    if file.folder {
        return install_dir(&source, &dest.join(dest_rel));
    }
    let names_folder = destination.trim().is_empty() || destination.ends_with(['/', '\\']);
    let target = if names_folder {
        let name = source_rel.file_name().ok_or_else(unsafe_path)?;
        dest.join(dest_rel).join(name)
    } else {
        dest.join(dest_rel)
    };
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent).map_err(|err| InstallError::io(parent, err))?;
    }
    fs::copy(&source, &target)
        .map(drop)
        .map_err(|err| InstallError::io(target, err))
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"<?xml version="1.0"?>
<config>
  <moduleName>Better Things</moduleName>
  <requiredInstallFiles>
    <folder source="core" destination="" />
  </requiredInstallFiles>
  <installSteps order="Explicit">
    <installStep name="Choose">
      <optionalFileGroups order="Explicit">
        <group name="Quality" type="SelectExactlyOne">
          <plugins order="Explicit">
            <plugin name="High">
              <description>Big textures</description>
              <files><folder source="high" destination="Textures" /></files>
              <conditionFlags><flag name="quality">high</flag></conditionFlags>
              <typeDescriptor><type name="Recommended"/></typeDescriptor>
            </plugin>
            <plugin name="Low">
              <files><folder source="low" destination="Textures" /></files>
              <conditionFlags><flag name="quality">low</flag></conditionFlags>
              <typeDescriptor><type name="Optional"/></typeDescriptor>
            </plugin>
          </plugins>
        </group>
      </optionalFileGroups>
    </installStep>
    <installStep name="Extras">
      <visible><dependencies operator="And"><flagDependency flag="quality" value="high"/></dependencies></visible>
      <optionalFileGroups>
        <group name="Extras" type="SelectAny">
          <plugins>
            <plugin name="Patch">
              <files><file source="patch\Patch.esp" destination="Patch.esp" /></files>
              <typeDescriptor><type name="Optional"/></typeDescriptor>
            </plugin>
          </plugins>
        </group>
      </optionalFileGroups>
    </installStep>
  </installSteps>
  <conditionalFileInstalls>
    <patterns>
      <pattern>
        <dependencies operator="And"><flagDependency flag="quality" value="low"/></dependencies>
        <files><file source="readme_low.txt" destination="" /></files>
      </pattern>
    </patterns>
  </conditionalFileInstalls>
</config>"#;

    fn write(path: &Path, body: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }

    fn package() -> (tempfile::TempDir, FomodInstaller) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Better Things");
        write(&root.join("fomod/ModuleConfig.xml"), CONFIG);
        write(&root.join("core/Better.esp"), "core");
        write(&root.join("high/rock.dds"), "high");
        write(&root.join("low/rock.dds"), "low");
        write(&root.join("patch/Patch.esp"), "patch");
        write(&root.join("readme_low.txt"), "low readme");
        let location = find_fomod(dir.path()).unwrap();
        assert_eq!(location.root, root);
        let installer =
            FomodInstaller::load(&location, "s1".into(), "fallback", &FileCheck::default()).unwrap();
        (dir, installer)
    }

    #[test]
    fn parses_steps_groups_and_options() {
        let (_dir, installer) = package();
        let wizard = &installer.wizard;
        assert_eq!(wizard.name, "Better Things");
        assert_eq!(wizard.steps.len(), 2);
        let group = &wizard.steps[0].groups[0];
        assert_eq!(group.kind, FomodGroupKind::SelectExactlyOne);
        assert_eq!(group.options[0].kind, FomodOptionKind::Recommended);
        assert_eq!(group.options[0].description.as_deref(), Some("Big textures"));
        assert!(wizard.steps[1].visible.is_some());
    }

    #[test]
    fn installs_the_chosen_files_and_follows_flags() {
        let (dir, installer) = package();
        let dest = dir.path().join("out");
        let choices = [
            FomodChoice { step: 0, group: 0, option: 0 },
            FomodChoice { step: 1, group: 0, option: 0 },
        ];
        installer.install(&choices, &dest).unwrap();
        assert_eq!(fs::read_to_string(dest.join("Better.esp")).unwrap(), "core");
        assert_eq!(fs::read_to_string(dest.join("Textures/rock.dds")).unwrap(), "high");
        assert!(dest.join("Patch.esp").is_file());
        assert!(!dest.join("readme_low.txt").exists());
    }

    #[test]
    fn hidden_steps_are_ignored_and_conditional_files_apply() {
        let (dir, installer) = package();
        let dest = dir.path().join("out");
        let choices = [
            FomodChoice { step: 0, group: 0, option: 1 },
            // The Extras step is hidden for the low option, so this is ignored.
            FomodChoice { step: 1, group: 0, option: 0 },
        ];
        installer.install(&choices, &dest).unwrap();
        assert_eq!(fs::read_to_string(dest.join("Textures/rock.dds")).unwrap(), "low");
        assert!(!dest.join("Patch.esp").exists());
        assert!(dest.join("readme_low.txt").is_file());
    }

    #[test]
    fn script_only_installers_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join("fomod/script.cs"), "class Script {}");
        let location = find_fomod(dir.path()).unwrap();
        assert!(matches!(
            FomodInstaller::load(&location, "s".into(), "x", &FileCheck::default()),
            Err(InstallError::ScriptedInstaller)
        ));
    }

    #[test]
    fn unsafe_sources_are_rejected() {
        let file = FileInstall {
            source: "..\\..\\evil.txt".into(),
            destination: None,
            folder: false,
            priority: 0,
            always: false,
            if_usable: false,
        };
        let dir = tempfile::tempdir().unwrap();
        assert!(copy_entry(dir.path(), &file, &dir.path().join("out")).is_err());
    }
}
