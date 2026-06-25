use ignore::WalkBuilder;
use std::collections::HashSet;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc};
use std::time::SystemTime;
use indicatif::ProgressBar;
use serde::{Serialize, Deserialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileMetadata {
    pub path: PathBuf,
    pub size: u64,
    pub last_accessed: SystemTime,
    pub file_id: u64, //used for deduplication of hard links
}

#[derive(Debug, Clone)]
pub struct DirEntry {
    pub path: PathBuf,
    pub total_size: u64,
    pub last_accessed: SystemTime,
    pub file_count: usize,
}

pub fn system_time_to_days(last_accessed: &SystemTime) -> u64 {
    const SECONDS_IN_A_DAY: u64 = 86_400;
    let now = SystemTime::now();

    match SystemTime::now().duration_since(*last_accessed) {
        Ok(duration) => duration.as_secs() / SECONDS_IN_A_DAY,
        Err(_) => 0,
    }
}

pub fn raw_scan_directory(target_path: &Path, pb: Arc<ProgressBar>) -> Vec<FileMetadata> {
    let (tx, rx) = mpsc::channel();

    let walker = WalkBuilder::new(target_path)
        .threads(num_cpus::get())
        .hidden(false)
        .git_ignore(false)
        .git_global(false)
        .git_exclude(false)
        .follow_links(false)
        .build_parallel();

    walker.run(|| {
        let tx = tx.clone();
        let pb = pb.clone();

        Box::new(move |result| {
            if let Ok(entry) = result {
                if entry.file_type().map_or(false, |ft| ft.is_file()) {
                    if let Ok(metadata) = entry.metadata() {
                        let mut hasher = DefaultHasher::new(); // used for generating  the approximated file id

                        let size = metadata.len();
                        let last_accessed =
                            metadata.accessed().unwrap_or_else(|_| SystemTime::now());

                        size.hash(&mut hasher);
                        last_accessed.hash(&mut hasher);

                        let file_id = hasher.finish(); // approximated file id

                        pb.inc(1);

                        if pb.position() % 5000 == 0 {
                            pb.set_message(format!("Found {} files entries...", pb.position()));
                        }

                        let file_info = FileMetadata {
                            path: entry.path().to_path_buf(),
                            size,
                            last_accessed,
                            file_id,
                        };

                        let _ = tx.send(file_info);
                    }
                }
            }
            ignore::WalkState::Continue
        })
    });

    drop(tx);

    rx.into_iter().collect()
}

pub fn dedup_scan_result(files: Vec<FileMetadata>) -> Vec<FileMetadata> {
    let mut seen_file_ids = HashSet::new();

    files
        .into_iter()
        .filter(|file| {
                seen_file_ids.insert(file.file_id)
        })
        .collect()
}
