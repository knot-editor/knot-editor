//! Runs one `files::search_text` over a local directory with the default
//! ignore policy, for timing against `rg` with hyperfine (the `grep_bench` example of `knot-model`).
//!
//! Usage: `grep_bench <directory> <pattern> [-i] [-w] [-F] [--limit <n>]
//! [--index]`, with `rg`'s meaning for the flags. `--limit` caps the matching
//! lines (default 100,000, the product's maximum), and `--index` lists the
//! files through a `FileIndex` over the directory, as the product does for a
//! workspace root, instead of walking the disk while searching. Prints the
//! matching line and file counts, and to standard error the time spent.

use std::{sync::Arc, time::Instant};

use knot_model::{
    buffer::FindOptions,
    files::{FileFilter, FileIndex, IgnorePolicy, TextQuery, search_text, search_text_in},
    filesystem::{FileSystemProviderRegistry, LocalFileSystemProvider},
    resource::ResourceUri,
};

fn main() {
    let mut options = FindOptions {
        case_sensitive: true,
        regex: true,
        ..FindOptions::default()
    };
    let mut limit = 100_000;
    let mut indexed = false;
    let mut positional = Vec::new();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--index" => indexed = true,
            "--limit" => {
                limit = arguments
                    .next()
                    .and_then(|limit| limit.parse().ok())
                    .expect("--limit takes a number");
            }
            "-i" => options.case_sensitive = false,
            "-w" => options.whole_word = true,
            "-F" => options.regex = false,
            _ => positional.push(argument),
        }
    }
    let [path, pattern] = positional.as_slice() else {
        panic!("usage: grep_bench <directory> <pattern> [-i] [-w] [-F] [--limit <n>] [--index]");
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
    let directory = ResourceUri::parse(&uri).expect("a resource URI");
    let policy = IgnorePolicy::default();
    let results = if indexed {
        let provider = providers.provider(&directory).expect("the local provider");
        let index = FileIndex::new(provider, directory.clone());
        let batches = pollster::block_on(async {
            index.scan(policy.clone()).await;
            index.batches(&directory, &policy).await
        })
        .expect("the directory is indexed");
        let listed = start.elapsed();
        let results = pollster::block_on(search_text_in(
            providers,
            &directory,
            futures::stream::iter(batches),
            &query,
            limit,
            &Default::default(),
            &Default::default(),
        ));
        eprintln!(
            "list {:.3} s, search {:.3} s",
            listed.as_secs_f64(),
            (start.elapsed() - listed).as_secs_f64()
        );
        results
    } else {
        let results = pollster::block_on(search_text(
            providers,
            &uri,
            &query,
            limit,
            &policy,
            &Default::default(),
            &Default::default(),
        ));
        eprintln!("walk and search {:.3} s", start.elapsed().as_secs_f64());
        results
    }
    .expect("search");
    let lines: usize = results.files.iter().map(|file| file.lines.len()).sum();
    println!("{lines} lines in {} files", results.files.len());
}
