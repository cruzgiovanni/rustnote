use crate::files::write_atomically;
use crate::state::State;
use std::cmp::Reverse;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const EXTENSION: &str = "md";
const NOTES_DIR: &str = "notes";
const TRASH_DIR: &str = "trash";
const MAX_ID_LEN: usize = 64;
const ID_ATTEMPTS: u32 = 1000;

#[cfg(target_os = "macos")]
const DATA_SUBDIR: &str = "Library/Application Support/rustnote";
#[cfg(not(target_os = "macos"))]
const DATA_SUBDIR: &str = ".local/share/rustnote";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteMeta {
    pub id: String,
    pub modified_ms: u128,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrashedNote {
    pub id: String,
    pub trashed_ms: u128,
}

struct TrashEntry {
    id: String,
    trashed_ms: u128,
    path: PathBuf,
}

#[derive(Default)]
struct LatestRevision(Mutex<u64>);

impl LatestRevision {
    fn write(&self, revision: u64, write: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let mut latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if revision > *latest {
            write()?;
            *latest = revision;
        }
        Ok(())
    }

    fn delete(&self, revision: u64, delete: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let mut latest = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        delete()?;
        *latest = revision.max(*latest);
        Ok(())
    }
}

pub struct Store {
    root: PathBuf,
    notes: PathBuf,
    trash: PathBuf,
    latest_note: LatestRevision,
    latest_state: LatestRevision,
}

impl Store {
    pub fn default_root() -> Option<PathBuf> {
        std::env::var_os("HOME").map(|home| PathBuf::from(home).join(DATA_SUBDIR))
    }

    pub fn open(root: impl Into<PathBuf>) -> io::Result<Self> {
        let root = root.into();
        let notes = root.join(NOTES_DIR);
        let trash = root.join(TRASH_DIR);
        fs::create_dir_all(&notes)?;
        fs::create_dir_all(&trash)?;
        Ok(Self {
            root,
            notes,
            trash,
            latest_note: LatestRevision::default(),
            latest_state: LatestRevision::default(),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn notes_dir(&self) -> &Path {
        &self.notes
    }

    pub fn trash_dir(&self) -> &Path {
        &self.trash
    }

    pub fn create(&self) -> io::Result<String> {
        let timestamp = epoch_ms(SystemTime::now());
        for attempt in 0..ID_ATTEMPTS {
            let id = candidate_id(timestamp, attempt);
            let created = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(self.note_path(&id)?);
            match created {
                Ok(_) => return Ok(id),
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            }
        }
        Err(io::Error::other("could not allocate a unique note id"))
    }

    pub fn read(&self, id: &str) -> io::Result<String> {
        fs::read_to_string(self.note_path(id)?)
    }

    pub fn first_readable(
        &self,
        ids: &[String],
        preferred: usize,
    ) -> (Option<(usize, String)>, Vec<String>) {
        let mut problems = Vec::new();
        let others = (0..ids.len()).filter(|&index| index != preferred);
        for index in std::iter::once(preferred).chain(others) {
            match self.read(&ids[index]) {
                Ok(text) => return (Some((index, text)), problems),
                Err(error) => problems.push(format!(
                    "could not open {}.{EXTENSION}: {error}",
                    ids[index]
                )),
            }
        }
        (None, problems)
    }

    pub fn read_head(&self, id: &str, max_bytes: u64) -> io::Result<String> {
        read_text_head(&self.note_path(id)?, max_bytes)
    }

    pub fn read_trashed_head(
        &self,
        id: &str,
        trashed_ms: u128,
        max_bytes: u64,
    ) -> io::Result<String> {
        let head = read_text_head(&self.trash_path(id, trashed_ms)?, max_bytes);
        head.map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => not_in_trash(id),
            _ => error,
        })
    }

    pub fn delete(&self, id: &str) -> io::Result<()> {
        fs::remove_file(self.note_path(id)?)
    }

    pub fn delete_revision(&self, id: &str, revision: u64) -> io::Result<()> {
        self.latest_note.delete(revision, || self.delete(id))
    }

    pub fn write(&self, id: &str, text: &str) -> io::Result<()> {
        self.write_with(id, |writer| writer.write_all(text.as_bytes()))
    }

    pub fn write_with(
        &self,
        id: &str,
        fill: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        write_atomically(&self.note_path(id)?, fill)
    }

    pub fn write_revision(
        &self,
        id: &str,
        revision: u64,
        fill: impl FnOnce(&mut dyn Write) -> io::Result<()>,
    ) -> io::Result<()> {
        self.latest_note
            .write(revision, || self.write_with(id, fill))
    }

    pub fn write_state(&self, state: &State, revision: u64) -> io::Result<()> {
        self.latest_state
            .write(revision, || state.save(&State::path_in(&self.root)))
    }

    pub fn list(&self) -> io::Result<Vec<NoteMeta>> {
        let mut notes = Vec::new();
        for entry in fs::read_dir(&self.notes)? {
            let path = entry?.path();
            let Some(id) = note_id(&path) else {
                continue;
            };
            let metadata = match fs::metadata(&path) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            notes.push(NoteMeta {
                id,
                modified_ms: metadata.modified().map_or(0, epoch_ms),
            });
        }
        notes.sort_by(|left, right| {
            right
                .modified_ms
                .cmp(&left.modified_ms)
                .then_with(|| left.id.cmp(&right.id))
        });
        Ok(notes)
    }

    pub fn move_to_trash(&self, id: &str) -> io::Result<()> {
        self.move_to_trash_at(id, SystemTime::now())
    }

    pub fn trashed_notes(&self) -> io::Result<Vec<TrashedNote>> {
        let mut notes: Vec<TrashedNote> = self
            .trash_entries()?
            .into_iter()
            .map(|entry| TrashedNote {
                id: entry.id,
                trashed_ms: entry.trashed_ms,
            })
            .collect();
        notes.sort_by_key(|note| Reverse(note.trashed_ms));
        Ok(notes)
    }

    pub fn restore(&self, id: &str) -> io::Result<()> {
        let target = self.note_path(id)?;
        let entry = self
            .trash_entries()?
            .into_iter()
            .filter(|entry| entry.id == id)
            .max_by_key(|entry| entry.trashed_ms)
            .ok_or_else(|| not_in_trash(id))?;
        if target.try_exists()? {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                format!("a note with id {id:?} already exists"),
            ));
        }
        fs::rename(entry.path, target)
    }

    pub fn delete_forever(&self, id: &str) -> io::Result<()> {
        let matching: Vec<TrashEntry> = self
            .trash_entries()?
            .into_iter()
            .filter(|entry| entry.id == id)
            .collect();
        if matching.is_empty() {
            return Err(not_in_trash(id));
        }
        matching
            .iter()
            .try_for_each(|entry| fs::remove_file(&entry.path))
    }

    pub fn empty_trash(&self) -> io::Result<usize> {
        self.delete_trash_where(|_| true)
    }

    pub fn delete_expired(&self, retention: Duration, now: SystemTime) -> io::Result<usize> {
        let cutoff = epoch_ms(now).saturating_sub(retention.as_millis());
        self.delete_trash_where(|entry| entry.trashed_ms <= cutoff)
    }

    fn move_to_trash_at(&self, id: &str, now: SystemTime) -> io::Result<()> {
        fs::rename(self.note_path(id)?, self.trash_path(id, epoch_ms(now))?)
    }

    fn delete_trash_where(&self, condition: impl Fn(&TrashEntry) -> bool) -> io::Result<usize> {
        let expired: Vec<TrashEntry> = self
            .trash_entries()?
            .into_iter()
            .filter(condition)
            .collect();
        expired
            .iter()
            .try_for_each(|entry| fs::remove_file(&entry.path))?;
        Ok(expired.len())
    }

    fn trash_entries(&self) -> io::Result<Vec<TrashEntry>> {
        let mut entries = Vec::new();
        for entry in fs::read_dir(&self.trash)? {
            entries.extend(trash_entry(entry?.path()));
        }
        Ok(entries)
    }

    fn note_path(&self, id: &str) -> io::Result<PathBuf> {
        let id = valid_id(id)?;
        Ok(self.notes.join(format!("{id}.{EXTENSION}")))
    }

    fn trash_path(&self, id: &str, trashed_ms: u128) -> io::Result<PathBuf> {
        let id = valid_id(id)?;
        Ok(self.trash.join(format!("{id}.{trashed_ms}.{EXTENSION}")))
    }
}

fn not_in_trash(id: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::NotFound,
        format!("note {id:?} is not in the trash"),
    )
}

fn valid_id(id: &str) -> io::Result<&str> {
    match is_valid_id(id) {
        true => Ok(id),
        false => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid note id: {id:?}"),
        )),
    }
}

fn is_valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_ID_LEN
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn candidate_id(timestamp: u128, attempt: u32) -> String {
    match attempt {
        0 => format!("n{timestamp}"),
        _ => format!("n{timestamp}_{attempt}"),
    }
}

fn epoch_ms(time: SystemTime) -> u128 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
}

fn markdown_stem(path: &Path) -> Option<&str> {
    if path.extension()? != EXTENSION {
        return None;
    }
    path.file_stem()?.to_str()
}

fn note_id(path: &Path) -> Option<String> {
    markdown_stem(path)
        .filter(|stem| is_valid_id(stem))
        .map(str::to_owned)
}

fn trash_entry(path: PathBuf) -> Option<TrashEntry> {
    let (id, trashed_ms) = markdown_stem(&path)?.rsplit_once('.')?;
    let id = is_valid_id(id).then(|| id.to_owned())?;
    let trashed_ms = trashed_ms.parse().ok()?;
    Some(TrashEntry {
        id,
        trashed_ms,
        path,
    })
}

fn read_text_head(path: &Path, max_bytes: u64) -> io::Result<String> {
    let mut head = read_head(path, max_bytes)?;
    let valid = match std::str::from_utf8(&head) {
        Ok(text) => text.len(),
        Err(error) if error.error_len().is_none() => error.valid_up_to(),
        Err(error) => return Err(io::Error::new(io::ErrorKind::InvalidData, error)),
    };
    head.truncate(valid);
    Ok(String::from_utf8(head).expect("truncated to valid UTF-8"))
}

fn read_head(path: &Path, max_bytes: u64) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    File::open(path)?.take(max_bytes).read_to_end(&mut head)?;
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::buffer::Buffer;
    use std::sync::Barrier;
    use std::thread::{scope, sleep};

    const HOUR: Duration = Duration::from_secs(3_600);

    fn open_store() -> (tempfile::TempDir, Store) {
        let root = tempfile::tempdir().unwrap();
        let store = Store::open(root.path().join("rustnote")).unwrap();
        (root, store)
    }

    fn file_names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn note(store: &Store, text: &str) -> String {
        let id = store.create().unwrap();
        store.write(&id, text).unwrap();
        id
    }

    fn listed_ids(store: &Store) -> Vec<String> {
        store
            .list()
            .unwrap()
            .into_iter()
            .map(|note| note.id)
            .collect()
    }

    fn trashed_ids(store: &Store) -> Vec<String> {
        store
            .trashed_notes()
            .unwrap()
            .into_iter()
            .map(|note| note.id)
            .collect()
    }

    #[test]
    fn creates_writes_and_reads() {
        let (_root, store) = open_store();
        let id = store.create().unwrap();
        assert_eq!(store.read(&id).unwrap(), "");
        store.write(&id, "# Oi\ncorpo").unwrap();
        assert_eq!(store.read(&id).unwrap(), "# Oi\ncorpo");
    }

    #[test]
    fn read_head_stops_at_a_whole_char() {
        let (_root, store) = open_store();
        let id = note(&store, "ação\nmais");
        assert_eq!(store.read_head(&id, 2).unwrap(), "a");
        assert_eq!(store.read_head(&id, 3).unwrap(), "aç");
        assert_eq!(store.read_head(&id, 4).unwrap(), "aç");
        assert_eq!(store.read_head(&id, 99).unwrap(), "ação\nmais");
        assert_eq!(
            store.read_head("missing", 10).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn trashed_heads_are_readable_until_the_note_leaves_the_trash() {
        let (_root, store) = open_store();
        let id = note(&store, "# Gone\nbody");
        store.move_to_trash(&id).unwrap();
        let trashed_ms = store.trashed_notes().unwrap()[0].trashed_ms;
        let read = || store.read_trashed_head(&id, trashed_ms, 6);
        assert_eq!(read().unwrap(), "# Gone");
        store.delete_forever(&id).unwrap();
        assert_eq!(read().unwrap_err().kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn each_trashed_copy_of_a_note_reads_its_own_text() {
        let (_root, store) = open_store();
        let id = note(&store, "first");
        store.move_to_trash_at(&id, UNIX_EPOCH + HOUR).unwrap();
        store.write(&id, "second").unwrap();
        store.move_to_trash_at(&id, UNIX_EPOCH + 2 * HOUR).unwrap();
        for (hours, text) in [(1, "first"), (2, "second")] {
            let trashed_ms = (hours * HOUR).as_millis();
            let read = store.read_trashed_head(&id, trashed_ms, 99);
            assert_eq!(read.unwrap(), text);
        }
    }

    #[test]
    fn deleting_skips_the_trash() {
        let (_root, store) = open_store();
        let kept = note(&store, "kept");
        let gone = note(&store, "gone");
        store.delete(&gone).unwrap();
        assert_eq!(listed_ids(&store), [kept]);
        assert!(trashed_ids(&store).is_empty());
        assert_eq!(
            store.delete(&gone).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
    }

    #[test]
    fn writing_leaves_no_staging_file() {
        let (_root, store) = open_store();
        let id = note(&store, "texto");
        assert_eq!(file_names(store.notes_dir()), vec![format!("{id}.md")]);
    }

    #[test]
    fn failed_write_keeps_the_previous_content() {
        let (_root, store) = open_store();
        let id = note(&store, "original");
        let outcome = store.write_with(&id, |writer| {
            writer.write_all(b"partial")?;
            Err(io::Error::other("disk exploded"))
        });
        assert!(outcome.is_err());
        assert_eq!(store.read(&id).unwrap(), "original");
        assert_eq!(file_names(store.notes_dir()), vec![format!("{id}.md")]);
    }

    fn write_text(store: &Store, id: &str, revision: u64, text: &str) -> io::Result<()> {
        store.write_revision(id, revision, |writer| writer.write_all(text.as_bytes()))
    }

    #[test]
    fn a_late_write_never_replaces_a_newer_revision() {
        let (_root, store) = open_store();
        let id = store.create().unwrap();
        write_text(&store, &id, 2, "newer").unwrap();
        for late in [1, 2] {
            write_text(&store, &id, late, "late").unwrap();
            assert_eq!(store.read(&id).unwrap(), "newer");
        }
        write_text(&store, &id, 3, "newest").unwrap();
        assert_eq!(store.read(&id).unwrap(), "newest");
    }

    #[test]
    fn a_revision_that_failed_can_be_written_again() {
        let (_root, store) = open_store();
        let id = note(&store, "before");
        store
            .write_revision(&id, 1, |_| Err(io::Error::other("disk full")))
            .unwrap_err();
        assert_eq!(store.read(&id).unwrap(), "before");
        write_text(&store, &id, 1, "after").unwrap();
        assert_eq!(store.read(&id).unwrap(), "after");
    }

    #[test]
    fn a_late_write_does_not_bring_a_deleted_note_back() {
        let (_root, store) = open_store();
        let id = note(&store, "gone");
        store.delete_revision(&id, 2).unwrap();
        for late in [1, 2] {
            write_text(&store, &id, late, "late").unwrap();
        }
        assert!(listed_ids(&store).is_empty());
    }

    #[test]
    fn a_failed_deletion_leaves_the_revision_to_be_written() {
        let (_root, store) = open_store();
        let id = note(&store, "before");
        store.delete_revision("missing", 1).unwrap_err();
        write_text(&store, &id, 1, "after").unwrap();
        assert_eq!(store.read(&id).unwrap(), "after");
    }

    #[test]
    fn revisions_racing_to_the_disk_end_on_the_newest() {
        const WRITERS: u64 = 8;
        const REVISIONS: u64 = 200;
        let (_root, store) = open_store();
        let id = store.create().unwrap();
        let start = Barrier::new(WRITERS as usize);
        scope(|threads| {
            for writer in 0..WRITERS {
                let (store, id, start) = (&store, &id, &start);
                threads.spawn(move || {
                    start.wait();
                    for revision in (1..=REVISIONS).filter(|revision| revision % WRITERS == writer)
                    {
                        write_text(store, id, revision, &revision.to_string()).unwrap();
                        let on_disk: u64 = store.read(id).unwrap().parse().unwrap();
                        assert!(on_disk >= revision, "{on_disk} replaced {revision}");
                    }
                });
            }
        });
        assert_eq!(store.read(&id).unwrap(), REVISIONS.to_string());
        assert_eq!(fs::read_dir(store.notes_dir()).unwrap().count(), 1);
    }

    #[test]
    fn a_late_state_never_replaces_a_newer_one() {
        let (_root, store) = open_store();
        let at = |cursor| State {
            cursor,
            ..State::default()
        };
        store.write_state(&at(2), 2).unwrap();
        store.write_state(&at(1), 1).unwrap();
        let saved = State::load(&State::path_in(store.root())).unwrap();
        assert_eq!(saved, at(2));
    }

    #[test]
    fn the_state_and_the_notes_count_their_revisions_apart() {
        let (_root, store) = open_store();
        let id = store.create().unwrap();
        store.write_state(&State::default(), 9).unwrap();
        write_text(&store, &id, 1, "text").unwrap();
        assert_eq!(store.read(&id).unwrap(), "text");
    }

    #[test]
    fn write_with_streams_straight_from_a_buffer() {
        let (_root, store) = open_store();
        let id = store.create().unwrap();
        let buffer = Buffer::from_text("do rope\n");
        store
            .write_with(&id, |writer| buffer.write_to(writer))
            .unwrap();
        assert_eq!(store.read(&id).unwrap(), "do rope\n");
    }

    #[test]
    fn one_unreadable_note_does_not_hide_the_others() {
        let (_root, store) = open_store();
        let fine = note(&store, "tudo bem");
        let broken = store.create().unwrap();
        fs::write(store.notes_dir().join(format!("{broken}.md")), b"\xFF").unwrap();
        let ids = [broken.clone(), fine];
        let (opened, problems) = store.first_readable(&ids, 0);
        assert_eq!(opened, Some((1, "tudo bem".to_owned())));
        assert_eq!(problems.len(), 1);
        assert!(problems[0].contains(&broken), "{}", problems[0]);
        let (opened, _) = store.first_readable(&ids[..1], 0);
        assert_eq!(opened, None);
    }

    #[test]
    fn a_dangling_link_does_not_break_the_list() {
        let (_root, store) = open_store();
        let kept = note(&store, "aqui");
        let link = store.notes_dir().join("n1.md");
        std::os::unix::fs::symlink(store.notes_dir().join("gone.md"), link).unwrap();
        assert_eq!(listed_ids(&store), [kept]);
    }

    #[test]
    fn lists_newest_first() {
        let (_root, store) = open_store();
        let older = note(&store, "# Primeira");
        sleep(Duration::from_millis(20));
        let newer = note(&store, "/math\n# Segunda\n1 + 1");
        assert_eq!(listed_ids(&store), [newer, older]);
    }

    #[test]
    fn ignores_files_that_are_not_notes() {
        let (_root, store) = open_store();
        fs::write(store.notes_dir().join("foto.png"), b"x").unwrap();
        fs::write(store.notes_dir().join("n1.md.tmp"), b"x").unwrap();
        fs::write(store.notes_dir().join("com espaco.md"), b"x").unwrap();
        fs::write(store.trash_dir().join("n1.md"), b"x").unwrap();
        fs::write(store.trash_dir().join("n1.abc.md"), b"x").unwrap();
        assert!(store.list().unwrap().is_empty());
        assert!(store.trashed_notes().unwrap().is_empty());
    }

    #[test]
    fn path_like_ids_are_rejected() {
        let (_root, store) = open_store();
        for invalid in ["../fora", "a/b", "", "a.b", "com espaco"] {
            assert!(store.read(invalid).is_err(), "{invalid:?}");
            assert!(store.write(invalid, "x").is_err(), "{invalid:?}");
            assert!(store.move_to_trash(invalid).is_err(), "{invalid:?}");
            assert!(store.restore(invalid).is_err(), "{invalid:?}");
            assert!(
                store.read_trashed_head(invalid, 1, 9).is_err(),
                "{invalid:?}"
            );
        }
    }

    #[test]
    fn ids_created_back_to_back_never_collide() {
        let (_root, store) = open_store();
        let mut ids: Vec<String> = (0..50).map(|_| store.create().unwrap()).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), 50);
    }

    #[test]
    fn trashing_hides_the_note_and_restoring_brings_it_back() {
        let (_root, store) = open_store();
        let kept = note(&store, "# Kept");
        let trashed = note(&store, "# Gone for now\nbody");

        store.move_to_trash(&trashed).unwrap();
        assert_eq!(listed_ids(&store), std::slice::from_ref(&kept));
        assert_eq!(trashed_ids(&store), std::slice::from_ref(&trashed));

        store.restore(&trashed).unwrap();
        assert_eq!(store.read(&trashed).unwrap(), "# Gone for now\nbody");
        assert_eq!(listed_ids(&store).len(), 2);
        assert!(trashed_ids(&store).is_empty());
    }

    #[test]
    fn restoring_keeps_the_original_position_in_the_list() {
        let (_root, store) = open_store();
        let older = note(&store, "older");
        sleep(Duration::from_millis(20));
        let newer = note(&store, "newer");
        store.move_to_trash(&older).unwrap();
        store.restore(&older).unwrap();
        assert_eq!(listed_ids(&store), [newer, older]);
    }

    #[test]
    fn missing_notes_report_not_found() {
        let (_root, store) = open_store();
        let kind = |result: io::Result<()>| result.unwrap_err().kind();
        assert_eq!(kind(store.move_to_trash("n1")), io::ErrorKind::NotFound);
        assert_eq!(kind(store.restore("n1")), io::ErrorKind::NotFound);
        assert_eq!(kind(store.delete_forever("n1")), io::ErrorKind::NotFound);
    }

    #[test]
    fn restore_never_overwrites_an_existing_note() {
        let (_root, store) = open_store();
        let id = note(&store, "first life");
        store.move_to_trash(&id).unwrap();
        store.write(&id, "second life").unwrap();
        let error = store.restore(&id).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(store.read(&id).unwrap(), "second life");
        assert_eq!(trashed_ids(&store), [id]);
    }

    #[test]
    fn expired_notes_are_deleted_by_age() {
        let (_root, store) = open_store();
        let start = SystemTime::now();
        let early = note(&store, "early");
        let late = note(&store, "late");
        store.move_to_trash_at(&early, start).unwrap();
        store.move_to_trash_at(&late, start + 3 * HOUR).unwrap();

        assert_eq!(store.delete_expired(2 * HOUR, start + HOUR).unwrap(), 0);
        assert_eq!(store.delete_expired(2 * HOUR, start + 4 * HOUR).unwrap(), 1);
        assert_eq!(trashed_ids(&store), [late]);
        assert_eq!(store.delete_expired(2 * HOUR, start + 5 * HOUR).unwrap(), 1);
        assert!(trashed_ids(&store).is_empty());
    }

    #[test]
    fn trash_is_newest_first() {
        let (_root, store) = open_store();
        let start = SystemTime::now();
        let first = note(&store, "first");
        let second = note(&store, "second");
        store.move_to_trash_at(&first, start).unwrap();
        store.move_to_trash_at(&second, start + HOUR).unwrap();
        assert_eq!(trashed_ids(&store), [second, first]);
    }

    #[test]
    fn notes_can_be_deleted_forever_one_by_one_or_all_at_once() {
        let (_root, store) = open_store();
        let ids: Vec<String> = (0..3)
            .map(|index| note(&store, &index.to_string()))
            .collect();
        ids.iter().for_each(|id| store.move_to_trash(id).unwrap());

        store.delete_forever(&ids[0]).unwrap();
        assert_eq!(trashed_ids(&store).len(), 2);
        assert_eq!(store.empty_trash().unwrap(), 2);
        assert!(file_names(store.trash_dir()).is_empty());
        assert!(listed_ids(&store).is_empty());
    }
}
