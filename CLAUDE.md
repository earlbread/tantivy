# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## About Tantivy

Tantivy is a full-text search engine library written in Rust, inspired by Apache Lucene. It is not a server but a library for building search engines. For a distributed search engine built on Tantivy, see [Quickwit](https://github.com/quickwit-oss/quickwit).

## Build and Test Commands

### Testing
```bash
# Run all tests
cargo test

# Run tests only (no examples)
make test

# Run tests with nextest (used in CI)
cargo nextest run --features mmap,stopwords,lz4-compression,zstd-compression,failpoints --verbose --workspace

# Run tests with quickwit features
cargo nextest run --features mmap,quickwit,failpoints --verbose --workspace

# Run doctests
cargo test --doc --features mmap,stopwords,lz4-compression,zstd-compression,failpoints --verbose --workspace

# Run failpoints tests (special binary for fail crate)
cargo test --test failpoints --features failpoints

# Run a single test
cargo test test_name
```

### Building
```bash
# Build with all features
cargo build --all-features

# Build with default features
cargo build

# Check compilation
cargo check
```

### Linting and Formatting
```bash
# Format code (requires nightly)
cargo +nightly fmt --all
make fmt

# Run clippy
cargo clippy --tests
```

### Benchmarks
```bash
# Build benchmarks (requires nightly for compilation check)
cargo +nightly bench --no-run --profile=dev --all-features

# Run specific benchmarks
cargo bench --bench analyzer
cargo bench --bench index-bench
cargo bench --bench agg_bench
```

### Examples
```bash
# Run an example
cargo run --example basic_search
cargo run --example aggregation
```

## Architecture Overview

### Index Structure
- **Index**: A collection of immutable segments. Each segment is an independent index identified by a UUID.
- **Segments**: Immutable units containing their own data structures. Files follow the pattern `segment-id.ext` where the extension indicates the segment component.
- **meta.json**: Tracks the list of segments and schema.
- **Commits**: One segment per indexing thread is written on commit, then meta.json is updated atomically.

### Core Components

**[core/](src/core)**: High-level index management
- Index creation, document addition/deletion, commits
- `Searcher`: Provides a snapshot view of the index by holding SegmentReaders
- Immutable once created - commits don't affect existing Searchers

**[schema/](src/schema)**: Document structure
- Strict schema defined before indexing
- Fields can be: stored in docstore, stored as fast fields, or indexed
- No native support for indexing a field multiple times with different tokenizers - users must duplicate fields before ingestion

**[directory/](src/directory)**: Storage abstraction
- `Directory` trait abstracts where data is stored
- Main implementations: `MmapDirectory` and `RamDirectory`

**[store/](src/store)**: Row-oriented document storage
- Stores fields marked as "stored" in the schema
- Compressed (LZ4/Zstd)
- Used for displaying search results (top K documents)
- Not meant for high-frequency access (>100 docs per query is a red flag)

**[fastfield/](src/fastfield)**: Column-oriented storage (DocValues in Lucene)
- Random access by DocId with bitpacking compression
- Used for: scoring, aggregations, filtering
- Includes facets ([fastfield/facet_reader.rs](src/fastfield/facet_reader.rs))

**[termdict/](src/termdict)**: Term dictionary
- Maps Term → TermInfo using FST (finite state transducer)
- Two-level: Term → TermOrdinal (FST), TermOrdinal → TermInfo (term info store)

**[postings/](src/postings)**: Inverted index posting lists
- Sorted DocId lists with term frequencies
- Organized in 128-document blocks
- Delta-encoded and bitpacked DocIds
- Last block uses variable int encoding

**[positions/](src/positions)**: Token positions for phrase queries
- Stores positions in `.pos` files
- Required for phrase queries like "the art of war"

**[fieldnorm/](src/fieldnorm)**: Document length information
- Number of tokens per field per document (used by BM25)
- Compressed: values up to 40 encoded unchanged, 1 byte per document

**[tokenizer/](src/tokenizer)**: Text processing
- Configurable tokenizers with token filters
- External crates available for CJK languages (tantivy-jieba, lindera, etc.)

**[query/](src/query)**: Query types and composition
- `Query` trait → `Weight` → `Scorer` (segment-specific)
- Combine queries with `BooleanQuery`
- Extend by implementing Query, Weight, and Scorer traits

**[collector/](src/collector)**: Result aggregation
- Defines how to process matched documents
- Implement `Collector` trait for custom aggregation logic

**[aggregation/](src/aggregation)**: Aggregation framework
- Histogram, range buckets, average, stats metrics

### Workspace Members
- **columnar**: Column storage implementation
- **sstable**: SSTable implementation (optional, for Quickwit)
- **stacker**: String stacking implementation
- **query-grammar**: Query parser AST (externalized to reduce compilation time)
- **bitpacker**: Bitpacking utilities
- **common**: Common utilities
- **tokenizer-api**: Tokenizer API (use this when implementing custom tokenizers)
- **ownedbytes**: Owned bytes utilities

### Key Concepts

**DocId**: Within a segment, documents are identified by a compact DocId in [0, max_doc). Allocated in insertion order. Enables efficient compression.

**Deletes**: Immutable data - deletes work via an "alive bitset" file (`segment_id.commit_opstamp.del`). Delete by term, not by document ID (no built-in primary key concept).

**Merges**: Background threads merge segments to:
- Remove tombstoned documents
- Reduce segment count (hundreds of segments impacts search performance)

**Opstamp**: Incremental ID identifying any operation (commit, add document, etc.)

## Features

Default: `mmap`, `stopwords`, `lz4-compression`, `columnar-zstd-compression`

Optional features:
- `mmap`: Memory-mapped file support
- `stopwords`: Stop word filtering
- `lz4-compression`: LZ4 compression for docstore
- `zstd-compression`: Zstd compression for docstore
- `columnar-zstd-compression`: Zstd compression in columnar storage
- `failpoints`: Failpoint testing support (for testing error paths)
- `unstable`: Unstable features for benchmarks
- `quickwit`: SSTable and async features for Quickwit
- `compare_hash_only`: Hash comparison for faster indexing (rare hash collisions possible)

## Development Notes

### Minimum Rust Version
- Rust 1.85+ (stable)
- Nightly required for formatting and some benchmarks

### Memory Constraints
- Search is O(1) in memory
- Indexing is sublinear in memory (practically)
- Designed for batch updates rather than real-time single-document updates

### Design Philosophy
- Immutable segments and data structures
- Fast startup time (<10ms)
- Documents become searchable after `IndexWriter.commit()` and `IndexReader` reload
- Existing Searchers provide a consistent snapshot view

### Data Structure Pattern
All data structures follow: Writer (in-memory mutable) → Serializer (writes immutable on-disk format) → Reader (reads from mmap, minimal anonymous memory)
