use crate::{exclude::Exclusions, queue, queue::document};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::PathBuf};

const SCHEMA: u32 = 1;
const MAX_BYTES: u64 = 128 * 1024;
const MAX_ENTRIES: usize = 256;

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    content = "values",
    rename_all = "snake_case",
    deny_unknown_fields
)]
pub enum Preset {
    Destinations(Vec<PathBuf>),
    Exclusions(Vec<String>),
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PresetFile {
    schema: u32,
    preset: Preset,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub enum Kind {
    Destinations,
    Exclusions,
}

impl Kind {
    fn suffix(self) -> &'static str {
        match self {
            Self::Destinations => ".favorite.json",
            Self::Exclusions => ".exclusions.json",
        }
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Entry {
    pub kind: Kind,
    pub name: String,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn valid_name(name: &str) -> bool {
    name == name.trim()
        && (1..=64).contains(&name.chars().count())
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_'))
}

impl Preset {
    pub fn kind(&self) -> Kind {
        match self {
            Self::Destinations(_) => Kind::Destinations,
            Self::Exclusions(_) => Kind::Exclusions,
        }
    }

    fn validate(&self) -> io::Result<()> {
        match self {
            Self::Destinations(paths) => {
                if !(1..=64).contains(&paths.len()) {
                    return Err(invalid("save 1 to 64 destinations per favorite"));
                }
                for path in paths {
                    queue::check_user_path(path)?;
                }
                Ok(())
            }
            Self::Exclusions(patterns) => {
                if patterns.is_empty() {
                    return Err(invalid("add at least one exclusion before saving"));
                }
                Exclusions::new(patterns).map(|_| ())
            }
        }
    }
}

// The portable catalog is beside the executable. A scan or failed read never
// creates it. Each explicit save adds a new independent, no-clobber document.
pub struct Library(PathBuf);

impl Library {
    pub fn beside_executable() -> io::Result<Self> {
        let exe = std::env::current_exe()?;
        let folder = exe
            .parent()
            .ok_or_else(|| invalid("cannot find the app folder"))?;
        Ok(Self(folder.join("FluxitPresets")))
    }

    fn location(&self, entry: &Entry) -> io::Result<PathBuf> {
        if !valid_name(&entry.name) {
            return Err(invalid(
                "use 1 to 64 letters, numbers, spaces, hyphens, or underscores",
            ));
        }
        let path = self
            .0
            .join(format!("{}{}", entry.name, entry.kind.suffix()));
        queue::check_user_path(&path)?;
        Ok(path)
    }

    pub fn list(&self) -> io::Result<Vec<Entry>> {
        self.scan().map(|(entries, _)| entries)
    }

    fn scan(&self) -> io::Result<(Vec<Entry>, usize)> {
        // Validate ancestors before reading, even when the catalog is absent.
        document::check_document_location(&self.0.with_extension("json"))?;
        match fs::symlink_metadata(&self.0) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((Vec::new(), 0)),
            Err(error) => return Err(error),
            Ok(_) => {}
        }
        document::check_document_location(&self.0.join("catalog.json"))?;
        let mut entries = Vec::new();
        let mut count = 0;
        for (index, item) in fs::read_dir(&self.0)?.enumerate() {
            count = index + 1;
            if index >= MAX_ENTRIES {
                return Err(invalid(
                    "the FluxitPresets folder has more than 256 entries",
                ));
            }
            let item = item?;
            if !item.file_type()?.is_file() {
                continue;
            }
            let name = item.file_name();
            let Some(name) = name.to_str() else { continue };
            for kind in [Kind::Destinations, Kind::Exclusions] {
                if let Some(name) = name.strip_suffix(kind.suffix())
                    && valid_name(name)
                {
                    entries.push(Entry {
                        kind,
                        name: name.into(),
                    });
                }
            }
        }
        entries.sort();
        Ok((entries, count))
    }

    pub fn save(&self, name: &str, preset: Preset) -> io::Result<()> {
        let entry = Entry {
            kind: preset.kind(),
            name: name.trim().into(),
        };
        let path = self.location(&entry)?;
        preset.validate()?;
        let mut bytes = serde_json::to_vec_pretty(&PresetFile {
            schema: SCHEMA,
            preset,
        })?;
        bytes.push(b'\n');
        if bytes.len() as u64 > MAX_BYTES {
            return Err(invalid("preset exceeds 128 KiB"));
        }
        if self.scan()?.1 >= MAX_ENTRIES {
            return Err(invalid("the FluxitPresets folder is full"));
        }
        match fs::create_dir(&self.0) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
        document::write_new_bytes(&path, &bytes)
    }

    pub fn load(&self, entry: &Entry) -> io::Result<Preset> {
        let path = self.location(entry)?;
        let bytes = document::read_bytes(&path, MAX_BYTES, "preset exceeds 128 KiB")?;
        let file: PresetFile = serde_json::from_slice(&bytes)?;
        if file.schema != SCHEMA {
            return Err(invalid(
                "unsupported preset version; the original was not changed",
            ));
        }
        if entry.kind != file.preset.kind() {
            return Err(invalid("preset contents do not match the file type"));
        }
        file.preset.validate()?;
        Ok(file.preset)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> (tempfile::TempDir, Library) {
        let root = tempfile::tempdir().unwrap();
        let library = Library(root.path().join("FluxitPresets"));
        (root, library)
    }

    #[test]
    fn catalog_is_opt_in_and_saves_separate_types_without_overwrite() {
        let (root, library) = fixture();
        assert!(library.list().unwrap().is_empty());
        assert!(!library.0.exists());
        let favorite =
            Preset::Destinations(vec![root.path().join("other"), root.path().join("first")]);
        let filters = Preset::Exclusions(vec!["*.tmp".into(), ".git".into()]);
        library.save("Daily", favorite.clone()).unwrap();
        library.save("Daily", filters.clone()).unwrap();
        let list = library.list().unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(library.load(&list[0]).unwrap(), favorite);
        assert_eq!(library.load(&list[1]).unwrap(), filters);
        let existing = library.location(&list[1]).unwrap();
        let original = fs::read(&existing).unwrap();
        assert_eq!(
            library
                .save("Daily", Preset::Exclusions(vec!["*.log".into()]))
                .unwrap_err()
                .kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(fs::read(&existing).unwrap(), original);
    }

    #[test]
    fn corrupt_future_wrong_type_unsafe_and_oversize_files_are_read_only() {
        let (_root, library) = fixture();
        fs::create_dir(&library.0).unwrap();
        let entry = Entry {
            kind: Kind::Exclusions,
            name: "Bad".into(),
        };
        let path = library.location(&entry).unwrap();
        for original in [
            b"{".to_vec(),
            br#"{"schema":2,"preset":{"kind":"exclusions","values":["*.tmp"]}}"#.to_vec(),
            br#"{"schema":1,"preset":{"kind":"destinations","values":["C:\\Valid"]}}"#.to_vec(),
            br#"{"schema":1,"preset":{"kind":"exclusions","values":["folder/file"]}}"#.to_vec(),
            vec![b' '; MAX_BYTES as usize + 1],
        ] {
            fs::write(&path, &original).unwrap();
            assert!(library.load(&entry).is_err());
            assert_eq!(fs::read(&path).unwrap(), original);
        }
        assert!(
            library
                .save("../escape", Preset::Exclusions(vec!["*.tmp".into()]))
                .is_err()
        );
        assert!(
            library
                .save("Bad", Preset::Destinations(vec!["C:relative".into()]))
                .is_err()
        );
    }

    #[test]
    fn concurrent_same_name_saves_keep_one_complete_file() {
        let (_root, library) = fixture();
        let library = std::sync::Arc::new(library);
        let gate = std::sync::Arc::new(std::sync::Barrier::new(2));
        let handles = ["*.tmp", "*.log"].map(|pattern| {
            let library = library.clone();
            let gate = gate.clone();
            std::thread::spawn(move || {
                gate.wait();
                library.save("Shared", Preset::Exclusions(vec![pattern.into()]))
            })
        });
        let [a, b] = handles.map(|handle| handle.join().unwrap());
        assert_ne!(a.is_ok(), b.is_ok());
        assert_eq!(
            a.err().or_else(|| b.err()).unwrap().kind(),
            io::ErrorKind::AlreadyExists
        );
        let list = library.list().unwrap();
        assert_eq!(list.len(), 1);
        assert!(library.load(&list[0]).is_ok());
    }
}
