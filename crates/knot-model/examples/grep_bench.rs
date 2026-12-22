//! Runs one `files::search_text` over a local directory with the default
//! ignore policy, for timing against `rg` with hyperfine (the `grep_bench` example of `knot-model`).
//!
//! Usage: `grep_bench <directory> <pattern> [-i] [-w] [-F] [--limit <n>]
//! [--index]`, with `rg`'s meaning for the flags. `--limit` caps the matching
//! lines (default 100,000, the product's maximum), and `--index` lists the
//! files through a `FileIndex` over the directory, as the product does for a
//! workspace root, instead of walking the disk first. Prints the matching line
//! and file counts, and to standard error the time spent and the time until the
//! first result.

use std::{
    sync::{Arc, mpsc},
    time::Instant,
};

use knot_model::{
    buffer::FindOptions,
    files::{
        FileFilter, FileIndex, IgnorePolicy, TextQuery, TextSearch, search_text, search_text_in,
    },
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
    let search = TextSearch {
        query: TextQuery::new(pattern, options, &FileFilter::default()).expect("a valid query"),
        limit,
        unsaved: Default::default(),
        cancel: Default::default(),
    };

    let start = Instant::now();
    let (sender, files) = mpsc::channel();
    let mut first = true;
    let sink = move |file| {
        if std::mem::take(&mut first) {
            eprintln!("first result {:.3} s", start.elapsed().as_secs_f64());
        }
        let _ = sender.send(file);
    };
    let directory = ResourceUri::parse(&uri).expect("a resource URI");
    let policy = IgnorePolicy::default();
    if indexed {
        let provider = providers.provider(&directory).expect("the local provider");
        let index = FileIndex::new(provider, directory.clone());
        let batches = pollster::block_on(async {
            index.scan(policy.clone()).await;
            index.batches(&directory, &policy).await
        })
        .expect("the directory is indexed");
        let listed = start.elapsed();
        let result = pollster::block_on(search_text_in(
            providers, &directory, batches, &search, sink,
        ));
        eprintln!(
            "list {:.3} s, search {:.3} s",
            listed.as_secs_f64(),
            (start.elapsed() - listed).as_secs_f64()
        );
        result
    } else {
        let result = pollster::block_on(search_text(providers, &uri, &policy, &search, sink));
        eprintln!("walk and search {:.3} s", start.elapsed().as_secs_f64());
        result
    }
    .expect("search");
    let files = files.try_iter().collect::<Vec<_>>();
    let lines: usize = files.iter().map(|file| file.lines.len()).sum();
    println!("{lines} lines in {} files", files.len());
}
