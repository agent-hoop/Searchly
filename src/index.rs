use std::{
    fs,
    path::{Path, PathBuf},
};

use ignore::WalkBuilder;
use rusqlite::{params, Connection};
use tantivy::{
    schema::{Schema, STORED, TEXT},
    Index, IndexWriter,
};

use crate::search::{SearchGroup, SearchOptions};

pub struct IndexSummary {
    pub files: usize,
}

pub struct IndexEngine {
    workspace: Option<PathBuf>,
    state: Option<Connection>,
    index: Option<Index>,
    index_writer: Option<IndexWriter>,
    max_file_bytes: u64,
}

impl IndexEngine {
    pub fn open() -> anyhow::Result<Self> {
        let state_dir = directories::ProjectDirs::from("dev", "FastFind", "FastFind")
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("fastfind"));
        fs::create_dir_all(&state_dir)?;
        let state = Connection::open(state_dir.join("fastfind.db"))?;
        state.execute_batch(
            "CREATE TABLE IF NOT EXISTS workspaces (
                path TEXT PRIMARY KEY,
                last_indexed INTEGER
            );
            CREATE TABLE IF NOT EXISTS files (
                workspace TEXT NOT NULL,
                path TEXT PRIMARY KEY,
                modified INTEGER,
                size INTEGER
            );",
        )?;
        Ok(Self {
            workspace: None,
            state: Some(state),
            index: None,
            index_writer: None,
            max_file_bytes: 5 * 1024 * 1024,
        })
    }

    pub fn open_workspace(&mut self, root: &Path) -> anyhow::Result<()> {
        self.workspace = Some(root.to_path_buf());
        let state_dir = directories::ProjectDirs::from("dev", "FastFind", "FastFind")
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| std::env::temp_dir().join("fastfind"));
        let project_dir = state_dir.join(format!("project_{}", stable_hash(root)));
        fs::create_dir_all(&project_dir)?;

        let mut schema_builder = Schema::builder();
        schema_builder.add_text_field("path", TEXT | STORED);
        let _content = schema_builder.add_text_field("content", TEXT);
        let schema = schema_builder.build();
        let index_dir = project_dir.join("index");
        let index = if index_dir.join("meta.json").exists() {
            Index::open_in_dir(&index_dir)?
        } else {
            fs::create_dir_all(&index_dir)?;
            let index = Index::create_in_dir(&index_dir, schema)?;
            index
        };
        let writer = index.writer_with_num_threads(2, 64 * 1024 * 1024)?;

        if let Some(state) = &mut self.state {
            state.execute(
                "INSERT OR REPLACE INTO workspaces(path, last_indexed) VALUES (?1, ?2)",
                params![root.to_string_lossy().as_ref(), 0],
            )?;
        }

        self.index = Some(index);
        self.index_writer = Some(writer);

        let mut paths = Vec::new();
        let mut builder = WalkBuilder::new(root);
        builder
            .hidden(false)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true);
        for entry in builder.build().filter_map(Result::ok) {
            if entry.file_type().is_some_and(|t| t.is_file()) {
                let path = entry.into_path();
                if is_binary_extension(&path) {
                    continue;
                }
                if let Ok(metadata) = fs::metadata(&path) {
                    if metadata.len() <= self.max_file_bytes {
                        paths.push(path);
                    }
                }
            }
        }

        self.rebuild_index(&paths)?;
        Ok(())
    }

    fn rebuild_index(&mut self, paths: &[PathBuf]) -> anyhow::Result<()> {
        let Some(index) = &self.index else {
            return Ok(());
        };
        let schema = index.schema();
        let path_field = schema.get_field("path").ok();
        let content_field = schema.get_field("content").expect("content field");
        let writer = self.index_writer.as_mut().unwrap();

        for path in paths {
            let Ok(bytes) = fs::read(path) else {
                continue;
            };
            if bytes.iter().take(8192).any(|b| *b == 0) {
                continue;
            }
            let Ok(content) = std::str::from_utf8(&bytes) else {
                continue;
            };
            let mut document = tantivy::TantivyDocument::new();
            if let Some(field) = path_field {
                document.add_text(field, path.to_string_lossy().as_ref());
            }
            document.add_text(content_field, content);
            writer.add_document(document)?;

            if let (Some(state), Some(root)) = (&self.state, &self.workspace) {
                let relative = path.strip_prefix(root).unwrap_or(path);
                let metadata = fs::metadata(path).ok();
                let modified = metadata
                    .as_ref()
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);
                let size = metadata.map(|m| m.len() as i64).unwrap_or(0);
                let _ = state.execute(
                    "INSERT OR REPLACE INTO files(workspace, path, modified, size) VALUES (?1, ?2, ?3, ?4)",
                    params![root.to_string_lossy().as_ref(), relative.to_string_lossy().as_ref(), modified, size],
                );
            }
        }
        writer.commit()?;
        Ok(())
    }

    pub fn summary(&self) -> IndexSummary {
        let count = self
            .state
            .as_ref()
            .and_then(|state| {
                state
                    .query_row(
                        "SELECT COUNT(*) FROM files WHERE workspace = ?1",
                        params![self
                            .workspace
                            .as_ref()
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_default()],
                        |row| row.get::<_, i64>(0),
                    )
                    .ok()
            })
            .unwrap_or(0);
        IndexSummary {
            files: count as usize,
        }
    }

    pub fn search(
        &self,
        query: &str,
        options: &SearchOptions,
        root: Option<&Path>,
        mut batch: impl FnMut(Vec<SearchGroup>) -> bool,
    ) -> anyhow::Result<Vec<SearchGroup>> {
        let Some(root) = root else {
            return Ok(Vec::new());
        };
        let mut groups = Vec::new();

        let mut builder = WalkBuilder::new(root);
        builder
            .hidden(false)
            .git_ignore(true)
            .git_global(true)
            .git_exclude(true);
        let haystack_query = if options.case_sensitive {
            query.to_string()
        } else {
            query.to_lowercase()
        };

        let regex = if options.regex {
            crate::search::compile_regex(query, options)
        } else {
            None
        };

        for entry in builder.build().filter_map(Result::ok) {
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let path = entry.into_path();
            if is_binary_extension(&path) {
                continue;
            }
            if path.extension().is_some_and(|ext| ext == "fastfind") {
                continue;
            }
            if let Ok(content) = crate::viewer::load_file(&path) {
                let matches = crate::search::find_matches(
                    &content,
                    &haystack_query,
                    options,
                    regex.as_ref(),
                    &path,
                );
                if !matches.is_empty() {
                    groups.push(SearchGroup {
                        path: path.clone(),
                        matches,
                    });
                }
            }
            if groups.len() >= 1000 {
                break;
            }
        }
        let _ = batch(groups.clone());
        Ok(groups)
    }
}

fn stable_hash(path: &Path) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    hasher.finish()
}

fn is_binary_extension(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase)
            .as_deref(),
        Some(
            "png"
                | "jpg"
                | "jpeg"
                | "gif"
                | "ico"
                | "pdf"
                | "zip"
                | "gz"
                | "tar"
                | "exe"
                | "dll"
                | "so"
                | "dylib"
                | "bin"
                | "woff"
                | "woff2"
                | "class"
                | "pyc"
        )
    )
}
