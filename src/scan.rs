use rayon::prelude::*;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs,
    io::Read,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, AtomicU8, Ordering::Relaxed},
        Mutex,
    },
    time::Duration,
};
pub const DIR: u32 = 16;
const SYSTEM: u32 = 4;
const EMPTY: u32 = 1 << 24;
const TEMP: u32 = 1 << 25;
const CACHE: u32 = 1 << 26;
const LEFT: u32 = 1 << 27;
const IMPORTANT: u32 = 1 << 28;
const LINK: u32 = 1024;
const LARGE: u64 = 100 * 1024 * 1024;
#[derive(Default)]
pub struct Progress {
    pub mode: AtomicU8,
    pub items: AtomicU64,
    pub bytes: AtomicU64,
    pub skipped: AtomicU64,
    pub total: AtomicU64,
    pub done: AtomicU64,
}
impl Progress {
    pub fn gate(&self) -> bool {
        while self.mode.load(Relaxed) == 1 {
            std::thread::sleep(Duration::from_millis(70))
        }
        self.mode.load(Relaxed) != 2
    }
    pub fn skip(&self) {
        self.skipped.fetch_add(1, Relaxed);
    }
    pub fn status(&self) -> Value {
        json!({"event":"progress","items":self.items.load(Relaxed),"bytes":self.bytes.load(Relaxed),"skipped":self.skipped.load(Relaxed),"total":self.total.load(Relaxed),"done":self.done.load(Relaxed)})
    }
}
pub struct Entry {
    pub name: Box<std::ffi::OsStr>,
    pub(crate) parent: u32,
    pub flags: u32,
    pub size: u64,
    pub date: u64,
}
fn classify(name: &str, parent: u32) -> u32 {
    let mut f = parent & (IMPORTANT | TEMP | CACHE | LEFT);
    if parent & SYSTEM != 0 {
        f |= IMPORTANT
    }
    match name {
        "windows"
        | "program files"
        | "program files (x86)"
        | "programdata"
        | "appdata"
        | "system volume information"
        | "$recycle.bin"
        | "boot"
        | "recovery"
        | "efi" => f |= IMPORTANT,
        "cache"
        | "caches"
        | "gpucache"
        | "code cache"
        | "inetcache"
        | "shadercache"
        | "d3dscache"
        | "cache_storage"
        | "cachestorage"
        | "deliveryoptimization" => f |= CACHE,
        "temp" | "tmp" | "temporary internet files" => f |= TEMP,
        "crashdumps" | "crash reports" | "windows.old" | "$windows.~bt" | "logs" | "backup"
        | "old" => f |= LEFT,
        _ => {}
    }
    if [".tmp", ".temp", ".partial", ".crdownload"]
        .iter()
        .any(|e| name.ends_with(e))
        || name.starts_with("~$")
    {
        f |= TEMP
    }
    if [".old", ".bak", ".dmp", ".log", ".orig"]
        .iter()
        .any(|e| name.ends_with(e))
    {
        f |= LEFT
    }
    if [".sys", ".dll", ".exe", ".dat", ".ini", ".reg"]
        .iter()
        .any(|e| name.ends_with(e))
    {
        f |= IMPORTANT
    }
    f
}
fn walk<'a>(
    scope: &rayon::Scope<'a>,
    path: PathBuf,
    parent: u32,
    flags: u32,
    entries: &'a Mutex<Vec<Entry>>,
    p: &'a Progress,
) {
    if !p.gate() {
        return;
    }
    let Ok(dir) = fs::read_dir(&path) else {
        p.skip();
        return;
    };
    let mut batch = Vec::with_capacity(64);
    let mut empty = true;
    let flush = |batch: &mut Vec<Entry>| {
        let mut v = entries.lock().unwrap();
        let mut jobs = vec![];
        for e in batch.drain(..) {
            if e.flags & (DIR | LINK) == DIR {
                jobs.push((path.join(&*e.name), v.len() as u32, e.flags))
            }
            v.push(e)
        }
        drop(v);
        for (sub, id, f) in jobs {
            scope.spawn(move |s| walk(s, sub, id, f, entries, p))
        }
    };
    for item in dir {
        empty = false;
        if !p.gate() {
            return;
        }
        let Ok(item) = item else {
            p.skip();
            continue;
        };
        let Ok(m) = item.metadata() else {
            p.skip();
            continue;
        };
        let name = item.file_name();
        let f = m.file_attributes() | classify(&name.to_string_lossy().to_ascii_lowercase(), flags);
        let size = if f & (DIR | LINK) == 0 {
            m.file_size()
        } else {
            0
        };
        if f & LINK != 0 {
            p.skip()
        }
        p.items.fetch_add(1, Relaxed);
        p.bytes.fetch_add(size, Relaxed);
        batch.push(Entry {
            name: name.into_boxed_os_str(),
            parent,
            flags: f,
            size,
            date: m.last_write_time(),
        });
        if batch.len() == 256 {
            flush(&mut batch)
        }
    }
    flush(&mut batch);
    if empty {
        entries.lock().unwrap()[parent as usize].flags |= EMPTY
    }
}
#[derive(Default)]
pub struct Index {
    pub rows: Vec<Entry>,
    pub hashes: HashMap<u32, String>,
    pub ids: Vec<u32>,
    pub key: String,
    pub hashed: bool,
}
impl Index {
    pub fn scan(path: PathBuf, p: &Progress) -> std::io::Result<Self> {
        let m = fs::symlink_metadata(&path)?;
        if !m.is_dir() || m.file_attributes() & LINK != 0 {
            return Err(std::io::Error::other(
                "Choose a local directory, not a link.",
            ));
        }
        let flags = path.components().fold(m.file_attributes(), |f, c| {
            f | classify(&c.as_os_str().to_string_lossy().to_ascii_lowercase(), f)
        });
        let entries = Mutex::new(vec![Entry {
            name: path.clone().into_os_string().into_boxed_os_str(),
            flags,
            parent: 0,
            size: 0,
            date: m.last_write_time(),
        }]);
        rayon::scope(|s| walk(s, path, 0, flags, &entries, p));
        let mut rows = entries.into_inner().unwrap();
        for i in (1..rows.len()).rev() {
            let par = rows[i].parent as usize;
            rows[par].size += rows[i].size;
        }
        Ok(Self {
            rows,
            ..Default::default()
        })
    }
    pub fn path(&self, mut id: u32) -> PathBuf {
        let mut parts = vec![];
        while id != 0 {
            let r = &self.rows[id as usize];
            parts.push(&r.name);
            id = r.parent
        }
        let mut path = PathBuf::from(&self.rows[0].name);
        for n in parts.into_iter().rev() {
            path.push(&**n)
        }
        path
    }
    pub fn duplicate_scan(&mut self, p: &Progress) {
        let mut sizes = HashMap::<u64, u32>::new();
        for r in &self.rows {
            if r.flags & (DIR | LINK | 0x1000 | 0x40000 | 0x400000) == 0 {
                *sizes.entry(r.size).or_default() += 1
            }
        }
        let ids: Vec<_> = self
            .rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                r.flags & (DIR | LINK | 0x1000 | 0x40000 | 0x400000) == 0 && sizes[&r.size] > 1
            })
            .map(|(i, _)| i as u32)
            .collect();
        drop(sizes);
        p.total.store(ids.len() as u64, Relaxed);
        let groups = Mutex::new(HashMap::<[u8; 32], (u32, Vec<u32>)>::new());
        ids.par_iter().for_each_init(
            || vec![0; 262144],
            |buf, &id| {
                if !p.gate() {
                    return;
                }
                let mut digest = || -> Option<[u8; 32]> {
                    let path = self.path(id);
                    let r = &self.rows[id as usize];
                    let meta = fs::symlink_metadata(&path).ok()?;
                    if meta.file_attributes() & (LINK | 0x1000 | 0x40000 | 0x400000) != 0
                        || meta.last_write_time() != r.date
                        || meta.len() != r.size
                    {
                        return None;
                    }
                    let mut file = fs::File::open(path).ok()?;
                    let mut hash = Sha256::new();
                    loop {
                        if !p.gate() {
                            return None;
                        }
                        let n = file.read(buf).ok()?;
                        if n == 0 {
                            break;
                        }
                        hash.update(&buf[..n]);
                        p.bytes.fetch_add(n as u64, Relaxed);
                    }
                    let after = file.metadata().ok()?;
                    if after.last_write_time() != r.date || after.len() != r.size {
                        return None;
                    }
                    Some(hash.finalize().into())
                };
                if let Some(h) = digest() {
                    groups
                        .lock()
                        .unwrap()
                        .entry(h)
                        .and_modify(|g| g.1.push(id))
                        .or_insert((id, vec![]));
                } else {
                    p.skip()
                }
                p.done.fetch_add(1, Relaxed);
            },
        );
        if !p.gate() {
            return;
        }
        self.hashes.clear();
        for (h, (first, others)) in groups.into_inner().unwrap() {
            if !others.is_empty() {
                let hex = h.iter().map(|b| format!("{b:02x}")).collect::<String>();
                for id in others.into_iter().chain([first]) {
                    self.hashes.insert(id, hex.clone());
                }
            }
        }
        self.hashed = true;
        self.key.clear();
    }
    fn matches(&self, id: u32, k: &str) -> bool {
        let r = &self.rows[id as usize];
        let f = r.flags;
        match k {
            "hidden" => f & 2 != 0,
            "large" => r.size >= LARGE,
            "empty" => f & EMPTY != 0,
            "temp" => f & TEMP != 0,
            "cache" => f & CACHE != 0,
            "left" => f & LEFT != 0,
            "duplicates" => self.hashes.contains_key(&id),
            "system" => f & (SYSTEM | IMPORTANT) != 0,
            "folders" => f & DIR != 0,
            "files" => f & DIR == 0,
            _ => true,
        }
    }
    pub fn summary(&self) -> Value {
        let mut counts = json!({});
        let mut cats = [0u64; 6];
        for i in 1..self.rows.len() {
            let r = &self.rows[i];
            for k in [
                "hidden",
                "large",
                "empty",
                "temp",
                "cache",
                "left",
                "duplicates",
            ] {
                if self.matches(i as u32, k) {
                    counts[k] = json!(counts[k].as_u64().unwrap_or(0) + 1)
                }
            }
            if r.flags & DIR != 0 {
                continue;
            }
            let ext = Path::new(&r.name)
                .extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase();
            let cat = match ext.as_str() {
                "jpg" | "png" | "jpeg" | "heic" | "webp" | "gif" | "raw" | "svg" => 0,
                "mp4" | "mkv" | "avi" | "mov" | "mp3" | "wav" | "flac" | "webm" => 1,
                "zip" | "7z" | "rar" | "iso" | "tar" | "gz" => 2,
                "pdf" | "docx" | "doc" | "txt" | "pptx" | "xlsx" | "csv" => 3,
                "dll" | "exe" | "msi" | "sys" => 4,
                _ => 5,
            };
            cats[cat] += r.size;
        }
        json!({"event":"summary","counts":counts,"cats":cats,"items":self.rows.len()-1,"size":self.rows[0].size,"hashed":self.hashed,"root":self.rows[0].name.to_string_lossy()})
    }
    pub fn row(&self, id: u32) -> Value {
        let r = &self.rows[id as usize];
        let f = r.flags;
        json!({"id":id,"name":r.name.to_string_lossy(),"path":self.path(id).to_string_lossy(),"size":r.size,"date":r.date/10000,"dir":f&DIR!=0,"hidden":f&2!=0,"system":f&SYSTEM!=0,"important":f&IMPORTANT!=0,"link":f&LINK!=0,"readonly":f&1!=0,"hash":self.hashes.get(&id),"flags":f&0xffffff})
    }
    pub fn query(&mut self, q: &Value) -> Value {
        let key = q["filter"].to_string();
        let a = &q["filter"];
        let kind = a["kind"].as_str().unwrap_or("");
        if self.key != key {
            let term = a["term"].as_str().unwrap_or("").trim().to_lowercase();
            let ext = a["ext"]
                .as_str()
                .unwrap_or("")
                .trim()
                .trim_start_matches('.')
                .to_lowercase();
            let min = a["min"].as_u64().unwrap_or(0);
            let max = a["max"].as_u64().unwrap_or(u64::MAX);
            let since = a["since"].as_u64().unwrap_or(0);
            let until = a["until"].as_u64().unwrap_or(u64::MAX);
            let mut ids: Vec<u32> = (1..self.rows.len() as u32)
                .into_par_iter()
                .filter(|&i| {
                    let r = &self.rows[i as usize];
                    self.matches(i, kind)
                        && r.size >= min
                        && r.size <= max
                        && r.date / 10000 >= since
                        && r.date / 10000 < until
                        && (term.is_empty()
                            || r.name.to_string_lossy().to_lowercase().contains(&term))
                        && (ext.is_empty()
                            || r.flags & DIR == 0
                                && Path::new(&r.name)
                                    .extension()
                                    .is_some_and(|s| s.to_string_lossy().to_lowercase() == ext))
                })
                .collect();
            ids.par_sort_unstable_by(|&i, &j| {
                let (x, y) = (&self.rows[i as usize], &self.rows[j as usize]);
                let cmp = match a["sort"].as_str() {
                    Some("name") => x.name.cmp(&y.name),
                    Some("date") => x.date.cmp(&y.date),
                    _ => x.size.cmp(&y.size),
                };
                let cmp = if a["desc"] == true {
                    cmp.reverse()
                } else {
                    cmp
                };
                cmp.then_with(|| {
                    if kind == "duplicates" {
                        self.hashes[&i].cmp(&self.hashes[&j])
                    } else {
                        i.cmp(&j)
                    }
                })
            });
            self.ids = ids;
            self.key = key;
        }
        let offset = q["offset"].as_u64().unwrap_or(0) as usize;
        let rows: Vec<_> = self
            .ids
            .iter()
            .skip(offset)
            .take(100)
            .map(|&i| self.row(i))
            .collect();
        json!({"event":"rows","rows":rows,"count":self.ids.len(),"seq":q["seq"]})
    }
}
