use criterion::{criterion_group, criterion_main, BatchSize, BenchmarkId, Criterion};
use rand::seq::SliceRandom;
use rand::thread_rng;
use ultrasafe_rs::state::{calc_bulls_cows_bytes, normalize_msg};

fn bench_normalize_msg(c: &mut Criterion) {
    let mut group = c.benchmark_group("normalize_msg");
    for len in [4_usize, 6, 8] {
        let input = "12345678";
        group.bench_with_input(BenchmarkId::from_parameter(len), &len, |b, &pin_len| {
            b.iter(|| normalize_msg(input, pin_len))
        });
    }
    group.finish();
}

fn bench_bulls_cows(c: &mut Criterion) {
    let secret = b"123456";
    let guesses = [b"654321", b"123456", b"555555", b"012345"];
    c.bench_function("calc_bulls_cows_bytes", |b| {
        b.iter_batched(
            || *guesses.choose(&mut thread_rng()).unwrap(),
            |guess| calc_bulls_cows_bytes(secret, guess),
            BatchSize::SmallInput,
        )
    });
}

criterion_group!(benches, bench_normalize_msg, bench_bulls_cows);
criterion_main!(benches);
