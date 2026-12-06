use std::path::Path;

/// The kind of text file, inferred from its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Plain,
    Markdown,
    Json,
    Rust,
    Toml,
    Yaml,
    Csv,
    Log,
    Html,
    Css,
    JavaScript,
    TypeScript,
    Python,
    C,
    Cpp,
    Go,
    Xml,
    Ini,
    Other,
}

impl FileKind {
    pub fn from_path(path: Option<&Path>) -> Self {
        let Some(ext) = path
            .and_then(|p| p.extension())
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            return Self::Plain;
        };

        match ext.as_str() {
            "txt" | "text" => Self::Plain,
            "md" | "markdown" | "mdown" => Self::Markdown,
            "json" | "jsonc" => Self::Json,
            "rs" => Self::Rust,
            "toml" => Self::Toml,
            "yaml" | "yml" => Self::Yaml,
            "csv" | "tsv" => Self::Csv,
            "log" => Self::Log,
            "html" | "htm" => Self::Html,
            "css" => Self::Css,
            "ts" | "tsx" | "mts" | "cts" => Self::TypeScript,
            "py" | "pyi" | "pyw" => Self::Python,
            "c" | "h" => Self::C,
            "cc" | "cpp" | "cxx" | "hpp" | "hh" | "hxx" => Self::Cpp,
            "go" => Self::Go,
            "js" | "mjs" | "cjs" | "jsx" => Self::JavaScript,
            "xml" | "svg" => Self::Xml,
            "ini" | "cfg" | "conf" | "properties" => Self::Ini,
            _ => Self::Other,
        }
    }

    /// Human readable name shown in the status bar.
    pub fn label(self) -> &'static str {
        match self {
            Self::Plain => "Plain Text",
            Self::Markdown => "Markdown",
            Self::Json => "JSON",
            Self::Rust => "Rust",
            Self::Toml => "TOML",
            Self::Yaml => "YAML",
            Self::Csv => "CSV",
            Self::Log => "Log",
            Self::Html => "HTML",
            Self::Css => "CSS",
            Self::JavaScript => "JavaScript",
            Self::TypeScript => "TypeScript",
            Self::Python => "Python",
            Self::C => "C",
            Self::Cpp => "C++",
            Self::Go => "Go",
            Self::Xml => "XML",
            Self::Ini => "Config",
            Self::Other => "Text",
        }
    }

    /// Prose-like files get soft wrapping by default; code-like files do not.
    pub fn default_wrap(self) -> bool {
        matches!(
            self,
            Self::Plain | Self::Markdown | Self::Csv | Self::Log | Self::Other
        )
    }

    /// Extension suggested in the Save As dialog.
    pub fn default_extension(self) -> &'static str {
        match self {
            Self::Plain | Self::Other => "txt",
            Self::Markdown => "md",
            Self::Json => "json",
            Self::Rust => "rs",
            Self::Toml => "toml",
            Self::Yaml => "yaml",
            Self::Csv => "csv",
            Self::Log => "log",
            Self::Html => "html",
            Self::Css => "css",
            Self::JavaScript => "js",
            Self::TypeScript => "ts",
            Self::Python => "py",
            Self::C => "c",
            Self::Cpp => "cpp",
            Self::Go => "go",
            Self::Xml => "xml",
            Self::Ini => "ini",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extensions_map_to_kinds() {
        assert_eq!(
            FileKind::from_path(Some(Path::new("a.md"))),
            FileKind::Markdown
        );
        assert_eq!(FileKind::from_path(Some(Path::new("a.RS"))), FileKind::Rust);
        assert_eq!(
            FileKind::from_path(Some(Path::new("a.json"))),
            FileKind::Json
        );
        assert_eq!(
            FileKind::from_path(Some(Path::new("a.xyz"))),
            FileKind::Other
        );
        assert_eq!(FileKind::from_path(Some(Path::new("a"))), FileKind::Plain);
        assert_eq!(FileKind::from_path(None), FileKind::Plain);
    }

    #[test]
    fn defaults_are_sensible() {
        assert!(FileKind::Markdown.default_wrap());
        assert!(!FileKind::Rust.default_wrap());
        assert_eq!(FileKind::Markdown.default_extension(), "md");
        assert_eq!(FileKind::Other.default_extension(), "txt");
    }
}
