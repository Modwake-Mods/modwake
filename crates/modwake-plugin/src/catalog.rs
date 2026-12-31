//! `catalog.toml`: how Modwake reads the JSON API of a mod site, so a plugin
//! can add an Explore tab for any site without code in Modwake.
//!
//! Every field that reads the JSON takes a path or a template:
//! - A path is a list of keys joined by dots, such as `author.name`. A key
//!   that meets an array reads it from every item (`tags.name` gives every tag
//!   name); a number picks one item (`files.0.url`).
//! - Text with `{braces}` is a template: each `{path}` is replaced by the value
//!   at that path, such as `https://site.com{canonicalPath}`.

use std::collections::BTreeMap;

use serde::Deserialize;

/// Contents of a plugin's catalog file.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogSpec {
    /// Stored with every mod downloaded from the site, such as `sotf-mods`.
    /// Letters, digits and `-` only.
    pub id: String,
    /// Shown in the interface, such as "SOTF Mods".
    pub name: String,
    /// Picture of the site: a file inside the plugin folder.
    pub icon: Option<String>,
    /// Kinds of projects, offered as a filter when there are several.
    #[serde(default)]
    pub types: Vec<CatalogOption>,
    /// Orders the site can sort by. The first one is the default.
    #[serde(default)]
    pub sorts: Vec<CatalogOption>,
    /// Sort used while the search box has text, such as `relevance`.
    pub search_sort: Option<String>,
    pub search: SearchSpec,
    pub categories: Option<CategoriesSpec>,
    pub project: ProjectSpec,
    pub versions: VersionsSpec,
}

/// A choice offered by the site: `id` is sent to the API, `name` is shown.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogOption {
    pub id: String,
    pub name: String,
}

/// The search request and how to read its answer.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSpec {
    pub url: String,
    /// Query parameters always sent, such as `game = "sotf"`.
    #[serde(default)]
    pub params: BTreeMap<String, String>,
    /// Names of the query parameters Modwake fills in.
    pub text_param: Option<String>,
    pub sort_param: Option<String>,
    pub type_param: Option<String>,
    /// Sent once for each picked category.
    pub category_param: Option<String>,
    /// Page number, counted from 1. Use it or `offset_param`.
    pub page_param: Option<String>,
    pub offset_param: Option<String>,
    pub limit_param: String,
    /// Largest page the site allows.
    #[serde(default = "default_max_limit")]
    pub max_limit: u32,
    /// Path of the list of projects in the answer.
    pub items: String,
    /// Path of the number of results. Without it, more pages are offered
    /// while pages come back full.
    pub total: Option<String>,
    pub fields: ProjectFields,
}

fn default_max_limit() -> u32 {
    50
}

/// How a project of the site maps to Modwake's fields.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectFields {
    pub id: String,
    pub slug: Option<String>,
    pub title: String,
    pub description: Option<String>,
    pub author: Option<String>,
    pub icon: Option<String>,
    /// A wide picture, for the cards view.
    pub image: Option<String>,
    /// Picture of the author.
    pub avatar: Option<String>,
    /// When the project was published.
    pub created: Option<String>,
    /// Bytes of its main file.
    pub size: Option<String>,
    pub downloads: Option<String>,
    pub follows: Option<String>,
    pub updated: Option<String>,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Paths whose values are all shown as categories.
    #[serde(default)]
    pub categories: Vec<String>,
    /// The project's page on the site.
    pub url: Option<String>,
}

/// Where the category filter comes from: the site, or a fixed list.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CategoriesSpec {
    pub url: Option<String>,
    /// Path of the list in the answer.
    #[serde(default)]
    pub items: String,
    /// Value sent to the search.
    #[serde(default = "default_category_id")]
    pub id: String,
    #[serde(default = "default_category_name")]
    pub name: String,
    /// Field holding the project type a category belongs to, to show only
    /// the categories of the selected type.
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// Used instead of `url`.
    #[serde(default)]
    pub list: Vec<CatalogOption>,
}

fn default_category_id() -> String {
    "id".into()
}

fn default_category_name() -> String {
    "name".into()
}

/// The page of one project. `{id}` in `url` is the project id.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectSpec {
    pub url: String,
    /// Path of the project inside the answer, when it is wrapped.
    #[serde(default)]
    pub root: String,
    /// Fields that differ from the search results.
    pub fields: Option<ProjectFields>,
    /// Long description, in Markdown or HTML.
    pub body: Option<String>,
    /// Path of the list of pictures.
    pub gallery: Option<String>,
    /// Inside each picture: its address and caption.
    #[serde(default = "default_gallery_url")]
    pub gallery_url: String,
    pub gallery_title: Option<String>,
    pub license: Option<String>,
    pub published: Option<String>,
    /// The author shown under Authors.
    pub member_name: Option<String>,
    pub member_avatar: Option<String>,
    #[serde(default)]
    pub links: Vec<LinkSpec>,
    /// Where the long description is when the project's answer lacks it.
    /// `body` then reads this answer.
    pub body_url: Option<String>,
    pub dependencies: Option<DependenciesSpec>,
}

/// The other projects a project needs.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependenciesSpec {
    /// Path of the list in the project's answer.
    pub items: String,
    /// The other project's id, as in the search results.
    pub id: String,
    pub name: String,
    pub url: Option<String>,
}

fn default_gallery_url() -> String {
    "url".into()
}

/// A link of the project page. Empty values are left out.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LinkSpec {
    pub label: String,
    pub url: String,
}

/// The versions of a project. `{id}` in `url` is the project id.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VersionsSpec {
    pub url: String,
    /// Path of the list, newest version first.
    #[serde(default)]
    pub items: String,
    /// The site lists versions in no useful order: Modwake sorts them by
    /// `published`.
    #[serde(default)]
    pub unsorted: bool,
    pub id: String,
    pub number: String,
    pub name: Option<String>,
    pub changelog: Option<String>,
    pub published: Option<String>,
    pub downloads: Option<String>,
    /// `release`, `beta` or `alpha`.
    pub channel: Option<String>,
    pub file_name: Option<String>,
    pub size: Option<String>,
    /// SHA-256 of the file, checked after the download.
    pub sha256: Option<String>,
    pub game_versions: Option<String>,
    pub loaders: Option<String>,
    /// Address of the file, usually a template.
    pub download: String,
}

impl CatalogSpec {
    pub fn parse(source: &str) -> Result<Self, String> {
        let spec: Self = toml::from_str(source).map_err(|err| err.to_string())?;
        spec.validate()?;
        Ok(spec)
    }

    fn validate(&self) -> Result<(), String> {
        if self.id.is_empty() || !self.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return Err(format!("catalog id {:?} may only use letters, digits and -", self.id));
        }
        if matches!(self.id.as_str(), "modrinth" | "nexus" | "curseforge" | "web" | "id") {
            return Err(format!("catalog id {:?} is reserved", self.id));
        }
        if self.search.page_param.is_some() == self.search.offset_param.is_some() {
            return Err("catalog search needs exactly one of page_param and offset_param".into());
        }
        let urls = [
            Some(&self.search.url),
            self.categories.as_ref().and_then(|c| c.url.as_ref()),
            Some(&self.project.url),
            self.project.body_url.as_ref(),
            Some(&self.versions.url),
        ];
        for url in urls.into_iter().flatten() {
            if !url.starts_with("https://") {
                return Err(format!("catalog address {url:?} must start with https://"));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
id = "site"
name = "Site"
sorts = [{ id = "new", name = "Newest" }]

[search]
url = "https://site.com/api/mods"
page_param = "page"
limit_param = "pageSize"
items = "items"
fields = { id = "id", title = "name" }

[project]
url = "https://site.com/api/mods/{id}"

[versions]
url = "https://site.com/api/mods/{id}/versions"
items = "items"
id = "id"
number = "version"
download = "https://site.com{downloadPath}"
"#;

    #[test]
    fn parses_and_checks_catalogs() {
        let spec = CatalogSpec::parse(SAMPLE).expect("valid");
        assert_eq!(spec.search.max_limit, 50);
        assert_eq!(spec.sorts[0].id, "new");
        assert!(CatalogSpec::parse(&SAMPLE.replace("id = \"site\"", "id = \"modrinth\"")).is_err());
        assert!(CatalogSpec::parse(&SAMPLE.replace("https://site.com/api/mods\"", "http://site.com\"")).is_err());
        let both = SAMPLE.replace("page_param = \"page\"", "page_param = \"page\"\noffset_param = \"offset\"");
        assert!(CatalogSpec::parse(&both).is_err());
    }
}
