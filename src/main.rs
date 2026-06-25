mod engine;
mod scanner;

use std::collections::HashSet;
use clap::Parser;
use indicatif::{ProgressBar, ProgressStyle};
use std::path::PathBuf;
use std::sync::Arc;
use std::fs;

/// RScan: A blazing-fast, parallel disk space analyzer and recommendation engine.
#[derive(Parser, Debug)]
#[command(author, version, about, long_about = None)]
struct Cli {
    /// The target directory to scan (defaults to current directory if omitted)
    #[arg(short, long, default_value = ".")]
    target: PathBuf,

    /// Number of top deletion candidates to show
    #[arg(short, long, default_value_t = 5)]
    limit: usize,

    /// Save the unique deduplicated files list to a binary cache file
    #[arg(long)]
    save: Option<PathBuf>,

    /// Skip scanning and load unique files directly from a binary cache file
    #[arg(long)]
    load: Option<PathBuf>,

    /// Exclude a specific directory path from the analysis
    #[arg(short, long)]
    exclude: Vec<PathBuf>,

    /// Load a file containing list of directory paths to exclude (one per line)
    #[arg(long)]
    exclude_file: Option<PathBuf>,
}

fn main() {
    let toptext = "__________            _________
\\______   \\          /   _____/ ________________  ______   ___________
 |       _/  ______  \\_____  \\_/ ___\\_  __ \\__  \\ \\____ \\_/ __ \\_  __ \\
 |    |   \\ /_____/  /        \\  \\___|  | \\// __ \\|  |_> >  ___/|  | \\/
 |____|_  /         /_______  /\\___  >__|  (____  /   __/ \\___  >__|
        \\/                  \\/     \\/           \\/|__|        \\/       \n
---------------------------------------------------------------------------";

    let args = Cli::parse();

    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::default_spinner()
            .tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏") // Smooth animation characters
            .template("{spinner:.green}{msg}")
            .expect("Static style template is valid"),
    );

    pb.set_message("Scanning filesystem...");
    pb.enable_steady_tick(std::time::Duration::from_millis(80));

    let shared_pb = Arc::new(pb);

    println!("{}", toptext);


    // --- Parse Exclusions ---
    let mut exclusions = HashSet::new();

    // CLI overrides
    for path in args.exclude {
        if let Ok(canonical) = path.canonicalize() {
            exclusions.insert(canonical);
        } else {
            exclusions.insert(path);
        }
    }

    // Exclusions from file
    if let Some(file_path) = args.exclude_file {
        println!("Loading exclusions from file: {:?}", file_path);
        if let Ok(content) = std::fs::read_to_string(&file_path) {
            for line in content.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() && !trimmed.starts_with('#') { // Skip empty lines and comments
                    let path = PathBuf::from(trimmed);
                    if let Ok(canonical) = path.canonicalize() {
                        exclusions.insert(canonical);
                    } else {
                        exclusions.insert(path);
                    }
                }
            }
        } else {
            eprintln!("Warning: Could not read exclusion file {:?}", file_path);
        }
    }

    if !exclusions.is_empty() {
        println!("Applied {} active folder exclusions.", exclusions.len());
    }



    let (unique_files, raw_scan_files_num, dedup_removed_files_num): (
        Vec<scanner::FileMetadata>,
        usize,
        usize,
    ) = if let Some(cache_path) = args.load {
        // LOAD CACHE MODE
        println!("Loading data from cache file: {:?}", cache_path);
        let bytes = fs::read(cache_path).expect("Failed to open cache file");

        (
            postcard::from_bytes(&bytes).expect("Failed to parse cache data"),
            0,
            0,
        )
    } else {
        // ACTIVE SCAN MODE
        println!("Target path: {:?}\n", args.target);

        let files = scanner::raw_scan_directory(&args.target, shared_pb.clone());
        let raw_scan_files_num = files.len();

        shared_pb.set_message("Deduplicating results...");

        let dedup_files = scanner::dedup_scan_result(files);
        let dedup_removed_files_num = raw_scan_files_num.saturating_sub(dedup_files.len());

        if let Some(cache_path) = args.save {
            println!("Saving unique file data to cache: {:?}", cache_path);
            let bytes = postcard::to_stdvec(&dedup_files).expect("Failed to serialize cache");
            fs::write(cache_path, bytes).expect("Failed to write cache file");
        }

        (dedup_files, raw_scan_files_num, dedup_removed_files_num)
    };

    shared_pb.set_message("Aggregating results...");
    let mut directories = engine::aggregate_directories(&unique_files, &args.target, &exclusions);

    shared_pb.finish_and_clear();

    println!(" Scanned {} files", raw_scan_files_num);
    println!(" Deduplication removed {} files", dedup_removed_files_num);
    println!("{} directories found\n", directories.len());

    directories.sort_by(|a, b| b.total_size.cmp(&a.total_size));
    println!("Top {} largest folders:", args.limit);

    for dir in directories.iter().take(args.limit) {
        let size_mb = dir.total_size as f64 / 1024.0 / 1024.0;
        println!(
            "- {:?} ({:.2} MB, {} files)",
            dir.path, size_mb, dir.file_count
        );
    }
}

