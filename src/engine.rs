use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use crate::scanner::{FileMetadata, DirEntry, system_time_to_days};

// 🟢 SENIOR HELPER: Forcefully standardizes Windows paths and strips UNC extra fluff
fn clean_path(path: &Path) -> String {
    let s = path.to_string_lossy().to_lowercase();
    // If the OS injected the verbatim \\?\ prefix, strip it out safely
    if let Some(stripped) = s.strip_prefix(r"\\?\") {
        stripped.to_string()
    } else {
        s
    }
}

pub fn aggregate_directories(
    files: &[FileMetadata],
    target_path: &Path,
    exclusions: &HashSet<PathBuf>
) -> Vec<DirEntry> {
    let mut dir_map: HashMap<PathBuf, (u64, SystemTime, usize)> = HashMap::new();

    // 1. Resolve target to absolute, then clean it to a pure string (e.g., "c:\users")
    let abs_target = target_path.canonicalize().unwrap_or_else(|_| target_path.to_path_buf());
    let target_str = clean_path(&abs_target);

    // 2. Clean all exclusion paths into standardized lowercase strings
    let exclusion_strings: Vec<String> = exclusions.iter().map(|p| clean_path(p)).collect();

    'file_loop: for file in files {
        let file_path_str = clean_path(&file.path);

        // Check exclusions
        for excl_str in &exclusion_strings {
            if file_path_str.starts_with(excl_str) {
                continue 'file_loop; // Skip excluded files entirely
            }
        }

        let mut current_path = file.path.parent();
        while let Some(path) = current_path {
            let path_buf = path.to_path_buf();
            let current_path_str = clean_path(&path_buf);

            // Boundary Check: If we climbed outside the target zone, stop
            if !current_path_str.starts_with(&target_str) {
                break;
            }

            let entry = dir_map.entry(path_buf.clone()).or_insert((0, file.last_accessed, 0));
            entry.0 += file.size;

            if file.last_accessed > entry.1 {
                entry.1 = file.last_accessed;
            }
            entry.2 += 1;

            // Stop climbing once we reach the exact target boundary folder
            if current_path_str == target_str {
                break;
            }

            current_path = path.parent();
        }
    }

    dir_map.into_iter().map(|(path, (total_size, last_accessed, file_count))| DirEntry {
        path, total_size, last_accessed, file_count
    }).collect()
}

pub fn generate_recommendations(directories: &[DirEntry]) -> Vec<crate::engine::Recommendation> {
    let mut recommendations = Vec::new();

    for dir in directories {
        let days_old = system_time_to_days(&dir.last_accessed);
        let size_gb = dir.total_size as f64 / 1024.0 / 1024.0 / 1024.0;

        // Score formula: (Size in GB) * (Days old + 1)
        let score = size_gb * (days_old as f64 + 1.0);

        // FIX: Changed 'days_old > 0' to just keeping folders larger than 50MB
        if dir.total_size > 50 * 1024 * 1024 {
            recommendations.push(Recommendation {
                path: dir.path.clone(),
                total_size_bytes: dir.total_size,
                days_old,
                file_count: dir.file_count,
                score,
            });
        }
    }

    recommendations.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    recommendations
}

#[derive(Debug)]
pub struct Recommendation {
    pub path: PathBuf,
    pub total_size_bytes: u64,
    pub days_old: u64,
    pub file_count: usize,
    pub score: f64,
}