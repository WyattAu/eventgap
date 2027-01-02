//! Throughput of normalization + similarity on realistic titles
//! (perf budget input, REQ-EVG-003).

#![allow(missing_docs)]

use criterion::{criterion_group, criterion_main, Criterion};

use eventgap_core::normalize::{jaccard, normalize_title};

fn bench(c: &mut Criterion) {
    let a = "Flooding disrupts power grid across south wales as substation fails";
    let other = "flooding disrupts rail services in south wales after storm damage";
    c.bench_function("normalize_title", |bencher| {
        bencher.iter(|| normalize_title(a));
    });
    c.bench_function("jaccard_pair", |bencher| {
        bencher.iter(|| {
            let _ = jaccard(a, other);
        });
    });
}

criterion_group!(benches, bench);
criterion_main!(benches);
