use crate::compared::{Outcome, compared, fixtures, listed, root};
use earnest_check::{Limits, explore};
use std::num::NonZeroUsize;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const MOST_STATES: usize = 20_000;

fn checked(path: &str, source: &str) -> String {
    match earnest_quint::read(path, source) {
        Ok(model) => {
            let limits = Limits {
                max_states: MOST_STATES,
                jobs: 1,
                ..Limits::default()
            };
            format!("{:?}", explore(&model, &limits))
        }
        Err(problems) => format!("unreadable: {problems:?}"),
    }
}

fn spawn_large<'scope, T: Send + 'scope>(
    scope: &'scope thread::Scope<'scope, '_>,
    work: impl FnOnce() -> T + Send + 'scope,
) -> thread::ScopedJoinHandle<'scope, T> {
    let stack = earnest_quint_syntax::STACK_NEEDED.max(earnest_check::WORKER_STACK);
    thread::Builder::new()
        .stack_size(stack)
        .spawn_scoped(scope, work)
        .expect("a reading thread starts")
}

#[test]
fn the_reader_reads_each_flattened_output_that_is_quint_s_byte_for_byte() {
    let stack = earnest_quint_syntax::STACK_NEEDED.max(earnest_check::WORKER_STACK);
    if crate::ran_on_a_stack_of(
        stack,
        the_reader_reads_each_flattened_output_that_is_quint_s_byte_for_byte,
    ) {
        return;
    }
    let recorded = listed(&fixtures()).expect("the recordings are read");
    let base = root();
    let next = AtomicUsize::new(0);
    let threads = thread::available_parallelism().map_or(4, NonZeroUsize::get);
    let (read, searched, field_names_searched) = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                spawn_large(scope, || {
                    let mut read = 0_usize;
                    let mut searched = 0_usize;
                    let mut field_names_searched = 0_usize;
                    loop {
                        let at = next.fetch_add(1, Ordering::Relaxed);
                        let Some(each) = recorded.get(at) else {
                            break (read, searched, field_names_searched);
                        };
                        let Ok(Outcome::Equal(ours)) = compared(each, &base) else {
                            continue;
                        };
                        read += 1;
                        let outcome = checked(&each.check.file, &ours.output().to_string());
                        if !outcome.starts_with("unreadable") {
                            searched += 1;
                            if each.check.file.ends_with("fieldnames.qnt")
                                || each.check.file.ends_with("records.qnt")
                            {
                                field_names_searched += 1;
                            }
                        }
                    }
                })
            })
            .collect();
        workers.into_iter().fold(
            (0_usize, 0_usize, 0_usize),
            |(read_total, searched_total, unreadable_total), worker| {
                let (wr, ws, wf) = worker.join().expect("a reading thread ends");
                (read_total + wr, searched_total + ws, unreadable_total + wf)
            },
        )
    });
    println!("{read} read, {searched} searched, the others unreadable");
    assert!(searched > 100, "only {searched} searched");
    assert!(
        field_names_searched >= 3,
        "the fieldNames samples were searched {field_names_searched} times"
    );
}
