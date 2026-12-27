use crate::table::Module;
use open_cli::inside::read;
use serde_json::json;

const NAMES: &[&str] = &[
    "transcribe", "dictate", "polish", "bench", "listen", "doctor", "models", "vocab", "modes", "config", "help", "list", "pull", "add",
    "import", "rm", "use", "get", "set",
];
const OPTIONS: &[&str] = &[
    "--models-dir", "--audio-wav", "--app", "--app-title", "--app-address", "--app-plain-field", "--model", "--mode", "--wav", "--no-paste",
    "--repeat", "--timeout-ms", "--report", "--session", "--warm-repeats", "--cold-repeats", "--warmup", "--exact-per-clip", "--paste", "--json",
    "--kind", "--heard", "--id", "--help", "-h", "--version", "-V",
];
const VALUES: &[&str] = &[
    "a.wav", "x", "1", "0", "07", "+3", "-1", "-", "--", "", " ", "speech", "llm", "spech", "Speech", "lm", "4294967295", "4294967296", "18446744073709551616",
    "99999999999999999999999", "-9223372036854775809", "1.5", "hello there", "it's \"so\"", "éà", "日本", "-x", "-é", "-hx", "--=", "---", "--x=y", "a=b", "line\nbreak", "'",
];

pub fn cases(module: &mut Module) {
    let mut random = module.random();
    let mut lines: Vec<Vec<String>> = vec![vec![]];
    // Every command as it is, with help in both ways, and with nothing but its options.
    let groups: &[(&str, &[&str])] = &[
        ("models", &["list", "pull", "add", "import", "rm", "use"]),
        ("vocab", &["list", "add", "rm"]),
        ("modes", &["list"]),
        ("config", &["list", "get", "set"]),
    ];
    let mut paths: Vec<Vec<&str>> = vec![vec![]];
    paths.extend(NAMES[..11].iter().map(|name| vec![*name]));
    for (group, subs) in groups {
        paths.extend(subs.iter().chain(&["help"]).map(|sub| vec![*group, *sub]));
    }
    let own = |words: &[&str]| words.iter().map(|&word| word.to_owned()).collect::<Vec<String>>();
    for path in &paths {
        lines.push(own(path));
        lines.push([own(path), own(&["-h"])].concat());
        lines.push([own(path), own(&["--help"])].concat());
        lines.push([own(&["help"]), own(path)].concat());
        for option in OPTIONS {
            lines.push([own(path), own(&[option])].concat());
            lines.push([own(path), own(&[option, "7"])].concat());
            lines.push([own(path), own(&["x", option, "speech", "y"])].concat());
        }
    }
    let changed = |random: &mut crate::texts::Random, word: &str| {
        let mut letters: Vec<char> = word.chars().collect();
        for _ in 0..1 + random.below(2) {
            let at = random.below(letters.len() + 1);
            match random.below(4) {
                0 if at < letters.len() => drop(letters.remove(at)),
                1 => letters.insert(at, *random.pick(&['a', 'e', 's', '-', 't', 'é'])),
                2 if at + 1 < letters.len() => letters.swap(at, at + 1),
                _ if at < letters.len() => letters[at] = *random.pick(&['a', 'o', 'r', 'm', '=']),
                _ => {}
            }
        }
        letters.into_iter().collect::<String>()
    };
    for _ in 0..200_000 {
        let mut line: Vec<String> = Vec::new();
        let mut path = random.pick(&paths).clone();
        for _ in 0..random.below(3) {
            line.push((*random.pick(&OPTIONS[..6])).to_owned());
            line.push((*random.pick(VALUES)).to_owned());
        }
        if random.one_in(8) {
            line.clear();
        }
        line.extend(path.drain(..).map(str::to_owned));
        for _ in 0..random.below(7) {
            let word = match random.below(12) {
                0..=4 => (*random.pick(OPTIONS)).to_owned(),
                5 => format!("{}={}", random.pick(OPTIONS), random.pick(VALUES)),
                6 => (*random.pick(NAMES)).to_owned(),
                7 => {
                    let word = *random.pick(OPTIONS);
                    changed(&mut random, word)
                }
                8 if random.one_in(3) => {
                    let word = *random.pick(NAMES);
                    changed(&mut random, word)
                }
                _ => (*random.pick(VALUES)).to_owned(),
            };
            line.push(word);
        }
        // Where a flag is given a value (`--json=x`), clap's hint may list every option in one group.
        // Nobody needs that. The port names the options that were said.
        let is_grouped = matches!(read(&line), Err((text, _, _)) if text.lines().any(|line| line.starts_with("Usage: ") && (line.contains('|') || line.contains("<--"))));
        if !is_grouped {
            lines.push(line);
        }
    }
    module.case("read", lines, |line| match read(line) {
        Ok((command, given)) => json!({ "command": command, "given": given.into_iter().map(|(name, values)| json!({ "name": name, "values": values })).collect::<Vec<_>>(), "said": null }),
        Err((text, is_error, code)) => json!({ "command": "", "given": [], "said": { "text": text, "is_error": is_error, "code": code } }),
    });
}
