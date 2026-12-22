//! The workspace file operations over a generated directory tree: the walk,
//! the file index and its query, and workspace text search.

use std::{
    hint::black_box,
    path::Path,
    sync::{Arc, atomic::AtomicBool, mpsc},
};

use criterion::{Criterion, criterion_group, criterion_main};
use knot_model::{
    buffer::FindOptions,
    files::{
        FileFilter, FileIndex, IgnorePolicy, TextQuery, TextSearch, search_text_in, walk,
        walk_batches,
    },
    filesystem::{FileSystemProviderRegistry, LocalFileSystemProvider},
    matching::{MatchStyle, Query},
    resource::ResourceUri,
};

const DIRECTORIES: usize = 100;
const FILES_PER_DIRECTORY: usize = 50;
const LINES_PER_FILE: usize = 200;

/// 5,000 Rust files of 200 lines in 100 directories.
fn generate(root: &Path) {
    for d in 0..DIRECTORIES {
        let directory = root.join(format!("module_{d}"));
        std::fs::create_dir_all(&directory).unwrap();
        for f in 0..FILES_PER_DIRECTORY {
            let mut text = String::new();
            for l in 0..LINES_PER_FILE / 4 {
                text.push_str(&format!(
                    "fn item_{d}_{f}_{l}(x: u32) -> u32 {{\n    let y = x + {l};\n    y\n}}\n"
                ));
            }
            std::fs::write(directory.join(format!("file_{f}.rs")), text).unwrap();
        }
    }
}

fn files(c: &mut Criterion) {
    let temporary = tempfile::tempdir().unwrap();
    generate(temporary.path());
    let uri = url::Url::from_directory_path(temporary.path().canonicalize().unwrap())
        .unwrap()
        .to_string();
    let mut providers = FileSystemProviderRegistry::default();
    providers
        .register("file", Arc::new(LocalFileSystemProvider::unrestricted()))
        .unwrap();
    let providers = Arc::new(providers);
    let policy = IgnorePolicy::default();
    let directory = ResourceUri::parse(&uri).unwrap();
    let all_files = pollster::block_on(walk(providers.clone(), &uri, &policy)).unwrap();
    assert_eq!(all_files.len(), DIRECTORIES * FILES_PER_DIRECTORY);
    let batches = pollster::block_on(walk_batches(
        providers.clone(),
        &uri,
        &policy,
        &AtomicBool::new(false),
    ))
    .unwrap();

    let mut group = c.benchmark_group("files_5k");
    group.sample_size(10);
    group.bench_function("walk", |bencher| {
        bencher.iter(|| black_box(pollster::block_on(walk(providers.clone(), &uri, &policy))));
    });

    let index = FileIndex::new(providers.provider(&directory).unwrap(), directory.clone());
    pollster::block_on(index.scan(policy.clone()));
    let query = Query::new("module_42 file_7", &[MatchStyle::Flex]);
    group.sample_size(50);
    group.bench_function("index_query", |bencher| {
        bencher.iter(|| {
            black_box(pollster::block_on(
                index.search(&directory, &query, 50, &policy),
            ))
        });
    });

    group.sample_size(10);
    let query = TextQuery::new(
        "item_42_7_",
        FindOptions {
            case_sensitive: true,
            ..FindOptions::default()
        },
        &FileFilter::default(),
    )
    .unwrap();
    let search = TextSearch {
        query,
        limit: usize::MAX,
        unsaved: Default::default(),
        cancel: Default::default(),
    };
    group.bench_function("text_search", |bencher| {
        bencher.iter(|| {
            let (sender, files) = mpsc::channel();
            pollster::block_on(search_text_in(
                providers.clone(),
                &directory,
                batches.clone(),
                &search,
                move |file| {
                    let _ = sender.send(file);
                },
            ))
            .unwrap();
            black_box(files.try_iter().collect::<Vec<_>>())
        });
    });
    group.finish();
}

criterion_group!(benches, files);
criterion_main!(benches);
