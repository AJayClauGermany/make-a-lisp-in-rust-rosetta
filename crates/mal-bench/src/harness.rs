//! What a workload is measured with.

use criterion::{BatchSize, Criterion, Throughput};

use crate::GroupId;

/// The amount of input one iteration of a workload processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// Bytes per iteration.
    Bytes(u64),
    /// Items per iteration.
    Elements(u64),
}

/// Something that measures workloads.
///
/// A workload is given as a function that prepares it and returns the routine
/// to measure, so preparation is never part of the measurement and does not
/// happen at all for a workload that is filtered out. Whether the routine
/// then runs a million times under a stopwatch or once under an instruction
/// counter is up to the harness.
pub trait Harness {
    /// Measure a routine that can be called again and again on the same
    /// state. Dropping what it returns is part of the measurement.
    fn repeat<T, R: FnMut() -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        input: Option<Input>,
        prepare: impl FnMut() -> R,
    );

    /// Measure a routine that uses up its input. `prepare` returns how to make
    /// one input, which is not measured, and the routine. Dropping what the
    /// routine returns is not measured either.
    fn batched<I, T, S: FnMut() -> I, R: FnMut(I) -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        input: Option<Input>,
        prepare: impl FnMut() -> (S, R),
    );
}

impl From<Input> for Throughput {
    fn from(input: Input) -> Self {
        match input {
            Input::Bytes(n) => Throughput::Bytes(n),
            Input::Elements(n) => Throughput::Elements(n),
        }
    }
}

/// Run time.
impl Harness for Criterion {
    fn repeat<T, R: FnMut() -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        input: Option<Input>,
        mut prepare: impl FnMut() -> R,
    ) {
        let mut group = self.benchmark_group(id.to_string());
        if let Some(input) = input {
            group.throughput(input.into());
        }
        group.bench_function(workload, |b| b.iter(prepare()));
        group.finish();
    }

    fn batched<I, T, S: FnMut() -> I, R: FnMut(I) -> T>(
        &mut self,
        id: &GroupId,
        workload: &str,
        input: Option<Input>,
        mut prepare: impl FnMut() -> (S, R),
    ) {
        let mut group = self.benchmark_group(id.to_string());
        if let Some(input) = input {
            group.throughput(input.into());
        }
        group.bench_function(workload, |b| {
            let (setup, routine) = prepare();
            b.iter_batched(setup, routine, BatchSize::SmallInput);
        });
        group.finish();
    }
}
