use crate::table::Module;

use open_text::nearby::pick::pick;

const CODE: &[&str] = &[
    "export const useAuthStore = create<AuthState>((set) => {})",
    "cat src/ledger_test.py invoice_0423.pdf 4c1e9ab",
    "kubectl get pods -n staging | grep CrashLoopBackOff",
    "https://fernhollow.example/docs/T3-Code/README.md?tab=1",
    "Assistant   Opus 5.6   High effort",
    "From: Kaitlyn Meyers <kaitlyn.meyers@fernhollow.example>",
    "Kaitlyn 10:02\tSiobhan 9:15\u{b}Priyanka Raghunathan",
    ".env .github/workflows/release.yml C:\\Users\\dana v1.2.3-beta.4",
    "\u{0}Kaitlyn\u{1b}Meyers and Lor\u{0}can’s “Bramblewick” (T3 Code Settings)",
    "GPT-6 Astra   MacBook Pro   HL-211 27B 14th Tuesday 14 Page 3",
    "Danke für die schnelle Antwort, wir treffen uns bei Wrenfield am Montag.",
    "Élodie ÜBER-Straße naïveté ǅungla ẞ Ⅷ ５.６ İstanbul",
    "a@b.example foo_bar-baz@x //double//slash// --flag=Value -x",
];

/// Windows as an app shows them: `n` of up to twelve lines each.
pub fn screens(module: &Module, n: usize) -> Vec<Vec<String>> {
    let mut random = module.random();
    let mut lines: Vec<String> = module.some_texts(6_000);
    lines.extend(crate::texts::fixtures());
    (0..n)
        .map(|_| {
            (0..random.below(12))
                .map(|_| {
                    let line = if random.one_in(3) {
                        (*random.pick(CODE)).to_owned()
                    } else {
                        random.pick(&lines).clone()
                    };
                    if random.one_in(6) {
                        let more = *random.pick(CODE);
                        format!(
                            "{line}{}{more}",
                            random.pick(&["\n", "\r\n", "   ", " ", "|"])
                        )
                    } else {
                        line
                    }
                })
                .collect()
        })
        .collect()
}

pub fn cases(module: &mut Module) {
    let mut windows: Vec<Vec<String>> = CODE.iter().map(|line| vec![(*line).to_owned()]).collect();
    windows.extend(module.texts().into_iter().map(|text| vec![text]));
    windows.extend(screens(module, 4_000));
    module.case("pick", windows, |pieces| {
        pick(pieces.iter().map(String::as_str))
            .into_iter()
            .map(|term| format!("{:?} {}", term.kind, term.text))
            .collect::<Vec<_>>()
    });
}
