use inflect_core::{Mode, VocabEntry, VocabId, VocabSource};
use inflect_text::{
    Formatting, ModelRewrite, VocabMatcher, apply_formatting, polish_with_matcher,
    polish_with_rules, remove_fillers, rewrite_from_model,
};
use std::hint::black_box;
use std::time::Instant;

const TRIALS: usize = 7;
const ITERS_PER_TRIAL: usize = 300;
const WARMUP_ITERS: usize = 100;

fn main() {
    let vocab = build_500_vocab();
    let transcript = build_200_word_transcript();
    let word_count = transcript.split_whitespace().count();
    let clean = Mode::clean();
    let pro = Mode::professional();

    println!(
        "Workload: {} words ({} bytes), {} vocab entries ({} total heard_as aliases)",
        word_count,
        transcript.len(),
        vocab.len(),
        vocab.iter().map(|v| v.heard_as.len()).sum::<usize>()
    );
    println!(
        "Config: {WARMUP_ITERS} warmup iters, {TRIALS} trials x {ITERS_PER_TRIAL} iters/trial\n"
    );

    let matcher = VocabMatcher::compile(&vocab);
    let sample_clean = polish_with_rules(&transcript, &clean, &vocab, Formatting::Smart).unwrap();
    let sample_pro = polish_with_rules(&transcript, &pro, &vocab, Formatting::Smart).unwrap();
    assert_eq!(
        sample_clean,
        polish_with_matcher(&transcript, &clean, &matcher, Formatting::Smart).unwrap()
    );
    assert_eq!(
        sample_pro,
        polish_with_matcher(&transcript, &pro, &matcher, Formatting::Smart).unwrap()
    );
    for expected in [
        "NoteSector",
        "NoteSector's",
        "Kubernetes",
        "Claude",
        "keep the note secret",
        "cloud storage",
    ] {
        assert!(
            sample_pro.contains(expected),
            "verification failed: output missing {expected:?}"
        );
    }
    println!(
        "Correctness verified: clean={} bytes, pro={} bytes, 0 errors\n",
        sample_clean.len(),
        sample_pro.len()
    );

    bench("VocabMatcher::compile (500 entries)", || {
        let m = VocabMatcher::compile(black_box(&vocab));
        black_box(m.hints().len())
    });

    bench("polish_with_matcher (clean, 200w, 500v)", || {
        let out = polish_with_matcher(
            black_box(&transcript),
            black_box(&clean),
            black_box(&matcher),
            Formatting::Smart,
        )
        .unwrap();
        black_box(out.len())
    });

    bench("polish_with_matcher (pro, 200w, 500v)", || {
        let out = polish_with_matcher(
            black_box(&transcript),
            black_box(&pro),
            black_box(&matcher),
            Formatting::Smart,
        )
        .unwrap();
        black_box(out.len())
    });

    // The Prompt rules cut openers and check every cut, so they read a rambling dictation.
    let rambling = "Okay so the import page is, um, really slow. We're gonna like basically \
        leave it open. Honestly, the log looks kind of empty. Can you check why the worker reads \
        all 40 files at once? "
        .repeat(3);
    for (label, mode) in [
        ("polish_with_matcher (clean, rambling 100w)", &clean),
        (
            "polish_with_matcher (prompt, rambling 100w)",
            &Mode::prompt(),
        ),
    ] {
        bench(label, || {
            let out = polish_with_matcher(
                black_box(&rambling),
                black_box(mode),
                black_box(&matcher),
                Formatting::Smart,
            )
            .unwrap();
            black_box(out.len())
        });
    }
    let rules =
        polish_with_matcher(&rambling, &Mode::prompt(), &matcher, Formatting::Smart).unwrap();
    // Wrong in one sentence of three, so every sentence is judged on its own.
    let edit =
        "The import page is really slow. The log looks empty. Check why the worker reads all \
        14 files at once. "
            .repeat(3);
    bench("rewrite_from_model, refused whole (100w)", || {
        let out = rewrite_from_model(
            black_box(&rambling),
            black_box(&edit),
            black_box(&rules),
            &Mode::prompt().kind,
            Formatting::Smart,
        );
        usize::from(matches!(out, ModelRewrite::Part { .. }))
    });

    bench("polish_with_rules COLD (clean, 200w, 500v)", || {
        let out = polish_with_rules(
            black_box(&transcript),
            black_box(&clean),
            black_box(&vocab),
            Formatting::Smart,
        )
        .unwrap();
        black_box(out.len())
    });

    bench("polish_with_rules COLD (pro, 200w, 500v)", || {
        let out = polish_with_rules(
            black_box(&transcript),
            black_box(&pro),
            black_box(&vocab),
            Formatting::Smart,
        )
        .unwrap();
        black_box(out.len())
    });

    println!("\nStage breakdown (pro, 200w, 500v precompiled):");
    let after_fillers = remove_fillers(&transcript).unwrap();
    let after_vocab = matcher.apply(&after_fillers);

    bench("  stage 1: remove_fillers", || {
        let out = remove_fillers(black_box(&transcript)).unwrap();
        black_box(out.len())
    });
    bench("  stage 2: VocabMatcher::apply", || {
        let out = matcher.apply(black_box(&after_fillers));
        black_box(out.len())
    });
    bench("  stage 3: apply_formatting (pro)", || {
        let out = apply_formatting(black_box(&after_vocab), black_box(&pro.kind)).unwrap();
        black_box(out.len())
    });
}

fn bench<F>(label: &str, mut f: F)
where
    F: FnMut() -> usize,
{
    let mut checksum = 0usize;
    for _ in 0..WARMUP_ITERS {
        checksum = checksum.wrapping_add(f());
    }

    let mut trial_p50s = Vec::with_capacity(TRIALS);
    let mut trial_p95s = Vec::with_capacity(TRIALS);
    let mut all_samples = Vec::with_capacity(TRIALS * ITERS_PER_TRIAL);

    for _ in 0..TRIALS {
        let mut samples = Vec::with_capacity(ITERS_PER_TRIAL);
        for _ in 0..ITERS_PER_TRIAL {
            let t0 = Instant::now();
            checksum = checksum.wrapping_add(f());
            samples.push(t0.elapsed().as_nanos() as u64);
        }
        samples.sort_unstable();
        trial_p50s.push(percentile(&samples, 50));
        trial_p95s.push(percentile(&samples, 95));
        all_samples.extend_from_slice(&samples);
    }
    black_box(checksum);

    trial_p50s.sort_unstable();
    trial_p95s.sort_unstable();
    all_samples.sort_unstable();

    let med_p50 = trial_p50s[trial_p50s.len() / 2];
    let min_p50 = trial_p50s[0];
    let max_p50 = *trial_p50s.last().unwrap();
    let overall_p95 = percentile(&all_samples, 95);

    println!(
        "{label:<44} p50={:>7.1} us (range {:>5.1}..{:>5.1} us)  p95={:>7.1} us",
        med_p50 as f64 / 1000.0,
        min_p50 as f64 / 1000.0,
        max_p50 as f64 / 1000.0,
        overall_p95 as f64 / 1000.0,
    );
}

fn percentile(sorted: &[u64], pct: usize) -> u64 {
    let idx = (sorted.len() * pct / 100).min(sorted.len() - 1);
    sorted[idx]
}

fn build_500_vocab() -> Vec<VocabEntry> {
    let mut entries = vec![
        mk("v-0", "NoteSector", &["note secret", "note sect or"]),
        mk("v-1", "Claude", &["cloud"]),
        mk("v-2", "Kubernetes", &["cube netties"]),
        mk("v-3", "Postgres", &["post gress"]),
        mk("v-4", "Anthropic", &["an tropic"]),
        mk("v-5", "TypeScript", &["type script"]),
        mk("v-6", "FastAPI", &["fast a p i"]),
        mk("v-7", "Tailwind", &["tail wind"]),
    ];

    let prefixes = [
        "Hyper", "Cloud", "Data", "Edge", "Flow", "Grid", "Mesh", "Nova", "Pulse", "Scale",
        "Signal", "Stream", "Sync", "Trace", "Vault", "Wave", "Core", "Deep", "Fast", "Meta",
    ];
    let suffixes = [
        "Base", "Bridge", "Cache", "Cast", "Craft", "Deck", "Engine", "Forge", "Gate", "Graph",
        "Hub", "Index", "Lab", "Link", "Metrics", "Node", "Pilot", "Port", "Proxy", "Pulse",
        "Query", "Relay", "Route", "Scope", "Stack",
    ];

    let mut id = entries.len();
    'outer: for p in prefixes {
        for s in suffixes {
            if entries.len() >= 500 {
                break 'outer;
            }
            let term = format!("{p}{s}");
            let alias = format!("{} {}", p.to_lowercase(), s.to_lowercase());
            let alias2 = format!("{} {}s", p.to_lowercase(), s.to_lowercase());
            entries.push(mk(&format!("v-{id}"), &term, &[&alias, &alias2]));
            id += 1;
        }
    }
    entries
}

fn mk(id: &str, term: &str, aliases: &[&str]) -> VocabEntry {
    VocabEntry {
        id: VocabId::new(id),
        term: term.to_owned(),
        heard_as: aliases.iter().map(|s| (*s).to_owned()).collect(),
        source: VocabSource::Manual,
        enabled: true,
        hits: 0,
        in_names: Vec::new(),
    }
}

fn build_200_word_transcript() -> String {
    let text = "\
um so like open note secret and check note secret's crawl errors on the staging domain right now \
period we we should refa- refactor the audio ring buffer first, you know, before adding streaming \
to the desktop app period new paragraph i dont think note sector finished running on kuberneties \
yet comma so lets keep the note secret until cloud storage finishes syncing the latest snapshot \
at 10 : 30 period the latency budget is $ 50 or 25 % faster than last quarter and we processed \
1 , 000 requests in 3 . 14 seconds period ask cloud to review the pull request diff and check \
note sektor plus notesector metrics before we ship the release build period \
um i mean we kind of want to verify that postgress and antropic endpoints stay healthy during \
peak traffic comma because i want to, uh, i need to confirm that the the ring buffer never drops \
samples when the microphone wakes up from idle period new paragraph \
we also need to update the landing page comma but keep the checkout flow exactly as it is while \
running type script checks and tail wind builds across mac and linux targets before friday period";
    text.to_owned()
}
