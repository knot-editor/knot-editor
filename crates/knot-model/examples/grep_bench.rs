//! Runs one `files::search_text` over a local directory with the default
//! ignore policy, for timing against `rg` with hyperfine (the `grep_bench` example of `knot-model`).
//!
//! Usage: `grep_bench <directory> <pattern> [-i] [-w] [-F]`, with `rg`'s
//! meaning for the flags. Prints the matching line and file counts, and to
//! standard error the time spent walking and searching.

use std::{sync::Arc, time::Instant};

use knot_model::{
    buffer::FindOptions,
    files::{FileFilter, IgnorePolicy, TextQuery, search_text_in, walk},
    filesystem::{FileSystemProviderRegistry, LocalFileSystemProvider},
    resource::ResourceUri,
};

fn main() {
    let mut options = FindOptions {
        case_sensitive: true,
        regex: true,
        ..FindOptions::default()
    };
    let mut positional = Vec::new();
    for argument in std::env::args().skip(1) {
        match argument.as_str() {
            "-i" => options.case_sensitive = false,
            "-w" => options.whole_word = true,
            "-F" => options.regex = false,
            _ => positional.push(argument),
        }
    }
    let [path, pattern] = positional.as_slice() else {
        panic!("usage: grep_bench <directory> <pattern> [-i] [-w] [-F]");
    };
    let path = std::fs::canonicalize(path).expect("the directory must exist");
    let uri = url::Url::from_directory_path(&path)
        .expect("an absolute directory path")
        .to_string();
    let mut providers = FileSystemProviderRegistry::default();
    providers
        .register("file", Arc::new(LocalFileSystemProvider::unrestricted()))
        .expect("register the local provider");
    let providers = Arc::new(providers);
    let query = TextQuery::new(pattern, options, &FileFilter::default()).expect("a valid query");

    let start = Instant::now();
    let files =
        pollster::block_on(walk(providers.clone(), &uri, &IgnorePolicy::default())).expect("walk");
    let walked = start.elapsed();
    let directory = ResourceUri::parse(&uri).expect("a resource URI");
    let results = pollster::block_on(search_text_in(
        providers,
        &directory,
        files,
        &query,
        usize::MAX,
        &Default::default(),
        &Default::default(),
    ))
    .expect("search");
    let searched = start.elapsed() - walked;
    let lines: usize = results.files.iter().map(|file| file.lines.len()).sum();
    println!("{lines} lines in {} files", results.files.len());
    eprintln!(
        "walk {:.3} s, search {:.3} s",
        walked.as_secs_f64(),
        searched.as_secs_f64()
    );
}
