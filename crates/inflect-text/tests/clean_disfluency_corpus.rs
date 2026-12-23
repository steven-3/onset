use inflect_core::{Mode, ModeKind};
use inflect_text::{
    Formatting, ModelRewrite, accept_clean_false_start_output, cuts_from_model,
    has_false_start_candidate, polish_with_rules,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Single-word, multi-copy, dash-joined, or short-phrase stutter.
    Stutter,
    /// Mid-phrase restart or cue-based false start / self-correction.
    FalseStart,
    /// Must remain unchanged (meant repeats, quoted/mentioned words, lists,
    /// numbers, letters, proper names, other languages, non-empty filler-only).
    MustKeep,
}

struct Case {
    id: &'static str,
    kind: Kind,
    input: &'static str,
    expected: &'static str,
}

const fn case(id: &'static str, kind: Kind, input: &'static str, expected: &'static str) -> Case {
    Case {
        id,
        kind,
        input,
        expected,
    }
}

const fn keep(id: &'static str, text: &'static str) -> Case {
    Case {
        id,
        kind: Kind::MustKeep,
        input: text,
        expected: text,
    }
}

/// 228-line disfluency corpus for Clean mode:
/// - 83 Stutter lines (written the way speech models emit them: commas, capitals, dashes, phrases)
/// - 29 FalseStart lines (mid-phrase restarts and cue-based abandoned fragments)
/// - 116 MustKeep lines (meant repeats, clause-boundary homographs, fronted clauses, comma-splice
///   repeats, emphatic repeats, quoted/mentioned words, lists, numbers, names, other languages)
const CORPUS: &[Case] = &[
    // =========================================================================
    // STUTTERS (80 lines): S01..S80
    // =========================================================================
    // Owner's reported examples and real Cohere / Parakeet forms
    case(
        "S01",
        Kind::Stutter,
        "we can probably wash, wash that up",
        "We can probably wash that up",
    ),
    case(
        "S02",
        Kind::Stutter,
        "we can probably wash wash that up",
        "We can probably wash that up",
    ),
    case(
        "S03",
        Kind::Stutter,
        "We can probably wash, wash that up.",
        "We can probably wash that up.",
    ),
    case(
        "S04",
        Kind::Stutter,
        "And I, I counted those tiles",
        "And I counted those tiles",
    ),
    case(
        "S05",
        Kind::Stutter,
        "And I, I counted those tiles.",
        "And I counted those tiles.",
    ),
    case(
        "S06",
        Kind::Stutter,
        "Into, into T3 code rather",
        "Into T3 code rather",
    ),
    case(
        "S07",
        Kind::Stutter,
        "into, into T3 code rather.",
        "Into T3 code rather.",
    ),
    // Single-word function-word stutters with commas (sentence-start and mid-sentence)
    case(
        "S08",
        Kind::Stutter,
        "I, I think we should ship it.",
        "I think we should ship it.",
    ),
    case(
        "S09",
        Kind::Stutter,
        "The, the tests are failing.",
        "The tests are failing.",
    ),
    case(
        "S10",
        Kind::Stutter,
        "The, The build broke on CI.",
        "The build broke on CI.",
    ),
    case(
        "S11",
        Kind::Stutter,
        "We, we need to check the logs.",
        "We need to check the logs.",
    ),
    case(
        "S12",
        Kind::Stutter,
        "You, you can merge it now.",
        "You can merge it now.",
    ),
    case(
        "S13",
        Kind::Stutter,
        "He, he pushed the fix already.",
        "He pushed the fix already.",
    ),
    case(
        "S14",
        Kind::Stutter,
        "She, she reviewed the diff yesterday.",
        "She reviewed the diff yesterday.",
    ),
    case(
        "S15",
        Kind::Stutter,
        "They, they updated the schema.",
        "They updated the schema.",
    ),
    case(
        "S16",
        Kind::Stutter,
        "It, it works on macOS.",
        "It works on macOS.",
    ),
    case(
        "S17",
        Kind::Stutter,
        "Check the, the ring buffer.",
        "Check the ring buffer.",
    ),
    case(
        "S18",
        Kind::Stutter,
        "Open a, a new terminal tab.",
        "Open a new terminal tab.",
    ),
    case(
        "S19",
        Kind::Stutter,
        "We need an, an integration test.",
        "We need an integration test.",
    ),
    case(
        "S20",
        Kind::Stutter,
        "Send it to, to the staging server.",
        "Send it to the staging server.",
    ),
    case(
        "S21",
        Kind::Stutter,
        "Put it in, in the root folder.",
        "Put it in the root folder.",
    ),
    case(
        "S22",
        Kind::Stutter,
        "Run it on, on the release build.",
        "Run it on the release build.",
    ),
    case(
        "S23",
        Kind::Stutter,
        "Look at, at the error message.",
        "Look at the error message.",
    ),
    case(
        "S24",
        Kind::Stutter,
        "Most of, of the checks passed.",
        "Most of the checks passed.",
    ),
    case(
        "S25",
        Kind::Stutter,
        "Wait for, for the worker to exit.",
        "Wait for the worker to exit.",
    ),
    case(
        "S26",
        Kind::Stutter,
        "Read from, from the local cache.",
        "Read from the local cache.",
    ),
    case(
        "S27",
        Kind::Stutter,
        "Start with, with the failing test.",
        "Start with the failing test.",
    ),
    case(
        "S28",
        Kind::Stutter,
        "And, and then run the suite.",
        "And then run the suite.",
    ),
    case(
        "S29",
        Kind::Stutter,
        "But, but we still need tests.",
        "But we still need tests.",
    ),
    case(
        "S30",
        Kind::Stutter,
        "If, if it fails, revert it.",
        "If it fails, revert it.",
    ),
    case(
        "S31",
        Kind::Stutter,
        "When, when the timer fires, wake up.",
        "When the timer fires, wake up.",
    ),
    case(
        "S32",
        Kind::Stutter,
        "Because, because the lock was held.",
        "Because the lock was held.",
    ),
    case(
        "S33",
        Kind::Stutter,
        "We can, can ship this today.",
        "We can ship this today.",
    ),
    case(
        "S34",
        Kind::Stutter,
        "We should, should add a guard here.",
        "We should add a guard here.",
    ),
    case(
        "S35",
        Kind::Stutter,
        "This will, will save a round trip.",
        "This will save a round trip.",
    ),
    case(
        "S36",
        Kind::Stutter,
        "The server is, is down right now.",
        "The server is down right now.",
    ),
    case(
        "S37",
        Kind::Stutter,
        "The tests were, were flaky earlier.",
        "The tests were flaky earlier.",
    ),
    case(
        "S38",
        Kind::Stutter,
        "I have, have a few notes.",
        "I have a few notes.",
    ),
    case(
        "S39",
        Kind::Stutter,
        "We just, just need one more pass.",
        "We just need one more pass.",
    ),
    case(
        "S40",
        Kind::Stutter,
        "Use this, this branch instead.",
        "Use this branch instead.",
    ),
    case(
        "S41",
        Kind::Stutter,
        "Check my, my latest commit.",
        "Check my latest commit.",
    ),
    case(
        "S42",
        Kind::Stutter,
        "Update our, our deployment script.",
        "Update our deployment script.",
    ),
    // Contraction stutters with commas and spaces
    case(
        "S43",
        Kind::Stutter,
        "I'm, I'm going to push it now.",
        "I'm going to push it now.",
    ),
    case(
        "S44",
        Kind::Stutter,
        "It's, it's not working right now.",
        "It's not working right now.",
    ),
    case(
        "S45",
        Kind::Stutter,
        "We're, we're almost ready to release.",
        "We're almost ready to release.",
    ),
    case(
        "S46",
        Kind::Stutter,
        "That's, that's a good point.",
        "That's a good point.",
    ),
    case(
        "S47",
        Kind::Stutter,
        "I don't, don't think that's right.",
        "I don't think that's right.",
    ),
    case(
        "S48",
        Kind::Stutter,
        "We can't, can't merge it yet.",
        "We can't merge it yet.",
    ),
    case(
        "S49",
        Kind::Stutter,
        "I'll, I'll check the benchmark next.",
        "I'll check the benchmark next.",
    ),
    // Content-word mid-clause stutters (verbs/adverbs/nouns continuing the clause)
    case(
        "S50",
        Kind::Stutter,
        "Let's check, check the logs first.",
        "Let's check the logs first.",
    ),
    case(
        "S51",
        Kind::Stutter,
        "We need to update, update the config file.",
        "We need to update the config file.",
    ),
    case(
        "S52",
        Kind::Stutter,
        "Please review, review the pull request.",
        "Please review the pull request.",
    ),
    case(
        "S53",
        Kind::Stutter,
        "Open, open the settings panel.",
        "Open the settings panel.",
    ),
    case(
        "S54",
        Kind::Stutter,
        "The build, build failed on Linux.",
        "The build failed on Linux.",
    ),
    case(
        "S55",
        Kind::Stutter,
        "We should probably, probably wait until Monday.",
        "We should probably wait until Monday.",
    ),
    case(
        "S56",
        Kind::Stutter,
        "Maybe, maybe we can simplify this.",
        "Maybe we can simplify this.",
    ),
    // Three-or-more copies and multiple stutters in one sentence
    case(
        "S57",
        Kind::Stutter,
        "I, I, I think we should wait.",
        "I think we should wait.",
    ),
    case(
        "S58",
        Kind::Stutter,
        "I I I think we should wait.",
        "I think we should wait.",
    ),
    case(
        "S59",
        Kind::Stutter,
        "The, the, the worker crashed again.",
        "The worker crashed again.",
    ),
    case(
        "S60",
        Kind::Stutter,
        "We we we need to fix this.",
        "We need to fix this.",
    ),
    case(
        "S61",
        Kind::Stutter,
        "We, we need to, to check the logs",
        "We need to check the logs",
    ),
    case(
        "S62",
        Kind::Stutter,
        "And I, I think we, we can wash, wash that up.",
        "And I think we can wash that up.",
    ),
    // Dash-joined and partial-word stutters
    case(
        "S63",
        Kind::Stutter,
        "I- I think we should wait.",
        "I think we should wait.",
    ),
    case(
        "S64",
        Kind::Stutter,
        "The- the server timed out.",
        "The server timed out.",
    ),
    case(
        "S65",
        Kind::Stutter,
        "I— I forgot to add the flag.",
        "I forgot to add the flag.",
    ),
    case(
        "S66",
        Kind::Stutter,
        "We — we should run the tests.",
        "We should run the tests.",
    ),
    case(
        "S67",
        Kind::Stutter,
        "Send it to - to the main channel.",
        "Send it to the main channel.",
    ),
    case(
        "S68",
        Kind::Stutter,
        "I -- I missed that edge case.",
        "I missed that edge case.",
    ),
    case(
        "S69",
        Kind::Stutter,
        "We should refa- refactor the parser.",
        "We should refactor the parser.",
    ),
    case(
        "S70",
        Kind::Stutter,
        "Th- the tests are passing now.",
        "The tests are passing now.",
    ),
    // Short-phrase stutters (2-word and 3-word, with space, comma, or dash)
    case(
        "S71",
        Kind::Stutter,
        "In the, in the config file.",
        "In the config file.",
    ),
    case(
        "S72",
        Kind::Stutter,
        "In the in the config file.",
        "In the config file.",
    ),
    case(
        "S73",
        Kind::Stutter,
        "to the, to the right folder.",
        "To the right folder.",
    ),
    case(
        "S74",
        Kind::Stutter,
        "I think, I think we should ship it.",
        "I think we should ship it.",
    ),
    case(
        "S75",
        Kind::Stutter,
        "We need to, we need to update the docs.",
        "We need to update the docs.",
    ),
    case(
        "S76",
        Kind::Stutter,
        "It was a, it was a quick fix.",
        "It was a quick fix.",
    ),
    case(
        "S77",
        Kind::Stutter,
        "In the — in the release notes.",
        "In the release notes.",
    ),
    // Stutters with intervening hesitations or surrounding punctuation
    case(
        "S78",
        Kind::Stutter,
        "I, um, I think we should wait.",
        "I think we should wait.",
    ),
    case(
        "S79",
        Kind::Stutter,
        "Yes, I, I agree with that.",
        "Yes, I agree with that.",
    ),
    case(
        "S80",
        Kind::Stutter,
        "We can clean, clean, and then ship it.",
        "We can clean, and then ship it.",
    ),
    case(
        "S81",
        Kind::Stutter,
        "She said that, that the meeting was cancelled.",
        "She said that the meeting was cancelled.",
    ),
    case(
        "S82",
        Kind::Stutter,
        "So so the plan is to launch in March.",
        "So the plan is to launch in March.",
    ),
    case(
        "S83",
        Kind::Stutter,
        "Let me let me check the logs.",
        "Let me check the logs.",
    ),
    case(
        "S84",
        Kind::Stutter,
        "We should, should probably restart it.",
        "We should probably restart it.",
    ),
    case(
        "S85",
        Kind::Stutter,
        "It just, just works.",
        "It just works.",
    ),
    case(
        "S86",
        Kind::Stutter,
        "They're going, going to ship tomorrow.",
        "They're going to ship tomorrow.",
    ),
    case(
        "S87",
        Kind::Stutter,
        "It's in the, in the config folder.",
        "It's in the config folder.",
    ),
    case(
        "S88",
        Kind::Stutter,
        "Can you, can you send that again?",
        "Can you send that again?",
    ),
    // =========================================================================
    // FALSE STARTS (25 lines): F01..F25
    // =========================================================================
    // Mid-phrase restarts
    case(
        "F01",
        Kind::FalseStart,
        "deploy those temp those workers that we named on Monday",
        "Deploy those workers that we named on Monday",
    ),
    case(
        "F02",
        Kind::FalseStart,
        "Deploy those temp, those workers that we named on Monday.",
        "Deploy those workers that we named on Monday.",
    ),
    case(
        "F03",
        Kind::FalseStart,
        "Open the staging, the production config.",
        "Open the production config.",
    ),
    case(
        "F04",
        Kind::FalseStart,
        "Check my local, my remote branch.",
        "Check my remote branch.",
    ),
    case(
        "F05",
        Kind::FalseStart,
        "Update that old, that new endpoint.",
        "Update that new endpoint.",
    ),
    case(
        "F06",
        Kind::FalseStart,
        "Put it in the first, in the second folder.",
        "Put it in the second folder.",
    ),
    case(
        "F07",
        Kind::FalseStart,
        "We need to fix, we need to refactor the parser.",
        "We need to refactor the parser.",
    ),
    case(
        "F08",
        Kind::FalseStart,
        "I was going, I am going to deploy it now.",
        "I am going to deploy it now.",
    ),
    case(
        "F09",
        Kind::FalseStart,
        "We should, uh, we need to ship it.",
        "We need to ship it.",
    ),
    case(
        "F10",
        Kind::FalseStart,
        "I want to, um, I need to check the logs.",
        "I need to check the logs.",
    ),
    // Cue-based abandoned fragments / self-corrections
    case(
        "F11",
        Kind::FalseStart,
        "Send it to Bob, wait, never mind, send it to Sarah.",
        "Send it to Sarah.",
    ),
    case(
        "F12",
        Kind::FalseStart,
        "Make it blue, scratch that, make it green.",
        "Make it green.",
    ),
    case(
        "F13",
        Kind::FalseStart,
        "Let's meet Tuesday, I mean Wednesday.",
        "Let's meet Wednesday.",
    ),
    case(
        "F14",
        Kind::FalseStart,
        "Open the staging, sorry, production dashboard.",
        "Open the production dashboard.",
    ),
    case(
        "F15",
        Kind::FalseStart,
        "Use the west bucket, no actually, the east bucket.",
        "Use the east bucket.",
    ),
    case(
        "F16",
        Kind::FalseStart,
        "Call David, wait no, call Sarah tomorrow.",
        "Call Sarah tomorrow.",
    ),
    case(
        "F17",
        Kind::FalseStart,
        "Push to main, oh wait, push to staging instead.",
        "Push to staging instead.",
    ),
    case(
        "F18",
        Kind::FalseStart,
        "Delete the cache, never mind, keep the cache.",
        "Keep the cache.",
    ),
    case(
        "F19",
        Kind::FalseStart,
        "Move the button left, actually, move it right.",
        "Move it right.",
    ),
    case(
        "F20",
        Kind::FalseStart,
        "Check the header, I meant the footer.",
        "Check the footer.",
    ),
    case(
        "F21",
        Kind::FalseStart,
        "Ship on Monday, or rather Tuesday morning.",
        "Ship on Tuesday morning.",
    ),
    case(
        "F22",
        Kind::FalseStart,
        "I'll email Tom, no sorry, I'll email Lisa.",
        "I'll email Lisa.",
    ),
    case(
        "F23",
        Kind::FalseStart,
        "Run the linter first, wait never mind, run the tests first.",
        "Run the tests first.",
    ),
    case(
        "F24",
        Kind::FalseStart,
        "Add a banner, scratch that, add a tooltip.",
        "Add a tooltip.",
    ),
    case(
        "F25",
        Kind::FalseStart,
        "Set the timeout to 90, no wait, 19 seconds.",
        "Set the timeout to 19 seconds.",
    ),
    case(
        "F26",
        Kind::FalseStart,
        "Change the color to blue, sorry, green.",
        "Change the color to green.",
    ),
    case(
        "F27",
        Kind::FalseStart,
        "The rent is twelve hundred, or rather, thirteen hundred.",
        "The rent is thirteen hundred.",
    ),
    case(
        "F28",
        Kind::FalseStart,
        "Book a table for Friday, scratch that, for Saturday.",
        "Book a table for Saturday.",
    ),
    case(
        "F29",
        Kind::FalseStart,
        "Pay the gas bill, scratch that, the water bill.",
        "Pay the water bill.",
    ),
    // =========================================================================
    // MUST KEEP (75 lines): K01..K75
    // =========================================================================
    // Emphatic and idiomatic repeats (K01..K20)
    keep("K01", "It is very, very good."),
    keep("K02", "It is very very good."),
    keep("K03", "No, no, no, don't do that."),
    keep("K04", "No no no that's my cousin."),
    keep("K05", "Yes, yes, I hear you."),
    keep("K06", "Bye, bye, see you tomorrow."),
    keep("K07", "Bye bye for now."),
    keep("K08", "Ha ha, that was hilarious."),
    keep("K09", "Ha, ha, very funny."),
    keep("K10", "I'm so, so sorry about that."),
    keep("K11", "It was really, really slow."),
    keep("K12", "Wait, wait, don't merge it yet."),
    keep("K13", "Please, please don't squash those commits."),
    keep("K14", "I love, love, love this design."),
    keep("K15", "I love love love this."),
    keep("K16", "It was a long, long time ago."),
    keep("K17", "Far, far away from here."),
    keep("K18", "Many, many people asked about it."),
    keep("K19", "Blah, blah, blah, you get the idea."),
    keep("K20", "Go, go, go!"),
    keep("K21", "Knock, knock, who is there?"),
    keep("K22", "Much, much better now."),
    keep("K23", "Okay, okay, I get it."),
    keep("K24", "Well, well, look who is here."),
    // Grammatical English doubles (K25..K31)
    keep("K25", "He had had enough."),
    keep("K26", "She had had a long week."),
    keep("K27", "I know that that is true."),
    keep("K28", "I think that that approach works."),
    keep("K29", "What it is is a caching bug."),
    keep("K30", "What it is, is a caching bug."),
    keep("K31", "The thing is, is that we need more time."),
    // Quoted, mentioned, code-word, contrastive, and filler-as-word (K32..K47)
    keep("K32", "Banana banana"),
    keep("K33", "The code word is banana banana."),
    keep("K34", "Just say um if you get stuck."),
    keep("K35", "Just say, um, if you get stuck."),
    keep("K36", "Don't say um so much in presentations."),
    keep("K37", "He said uh before answering the question."),
    keep("K38", "The word um is a common hesitation."),
    keep("K39", "Stop saying um and uh during demos."),
    keep("K40", "Filter out um and uh from transcripts."),
    keep("K41", "Type hmm in the search box."),
    keep("K42", "He said \"the, the\" as an example."),
    keep("K43", "Put \"clean, clean\" in the test fixture."),
    keep("K44", "The test checks `the, the` and `I, I`."),
    keep("K45", "If I say stop, stop okay?"),
    keep("K46", "We need it done, done before Friday."),
    keep("K47", "We need a win-win outcome and a fifty-fifty split."),
    // Proper names and places (K48..K54)
    keep("K48", "New York, New York is a classic song."),
    keep("K49", "We flew to Bora Bora last summer."),
    keep("K50", "Walla Walla is in Washington."),
    keep("K51", "Book a table at Nobu, Nobu, for eight."),
    keep("K52", "We visited Pago Pago on the cruise."),
    keep("K53", "The band Duran Duran played last night."),
    keep("K54", "Sing Sing is an old prison in New York."),
    // Numbers, letters, spelling, and lists (K55..K62)
    keep("K55", "The code is one, one, two."),
    keep("K56", "The code is 1, 1, 2."),
    keep("K57", "My PIN is 4, 4, 2, 9."),
    keep("K58", "The grades are A, A, B."),
    keep("K59", "Row labels are B, B, C, D."),
    keep("K60", "Type X, X, Y into the form."),
    keep("K61", "Bring apples, pears, bananas, and milk."),
    keep("K62", "The sequence goes up, up, down, down."),
    // False-start lookalikes and non-empty filler-only inputs (K63..K69)
    keep("K63", "I'm sorry we missed the deadline."),
    keep("K64", "Never mind the warning, it's harmless."),
    keep("K65", "No, actually I think your version is right."),
    keep("K66", "Those rules and those tests both pass."),
    keep("K67", "Wait, never mind."),
    keep("K68", "Hmm."),
    keep("K69", "Um"),
    // Other languages (K70..K75)
    keep("K70", "Il a dit oui, oui, bien sûr."),
    keep("K71", "Er sagte ja, ja, das stimmt."),
    keep("K72", "Si, si, capisco perfettamente."),
    keep("K73", "Tudo bem, tudo bem, vamos continuar."),
    keep("K74", "Uno, dos, tres, cuatro."),
    keep("K75", "我们今天开会讨论一下项目进度。"),
    // Clause-boundary comma-joined homographs (K76..K81)
    keep(
        "K76",
        "If you see a scratch, scratch that area lightly with the polish.",
    ),
    keep("K77", "When you find a match, match the colors."),
    keep("K78", "If you see a draft, draft a reply."),
    keep("K79", "Got a light, light the candle."),
    keep("K80", "Press the button, button up your coat."),
    keep("K81", "Train the model, model the data."),
    // Emphatic repeats across sentence start, idiom, and full clause (K82..K91)
    keep("K82", "Row, row, row your boat."),
    keep("K83", "Work, work, work, that's all he does."),
    keep("K84", "Never, never give up."),
    keep("K85", "Water, water everywhere."),
    keep("K86", "It's going, going, gone."),
    keep("K87", "Help, help, someone help!"),
    keep("K88", "Hello, hello, is this thing on?"),
    keep("K89", "Again, again, the kids shouted."),
    keep("K90", "Sorry, sorry, I didn't see you there."),
    keep("K91", "I love you, I love you, I love you."),
    // Meaning-reversing cue, reduced relative, parallel list, comma-splice & coordinated repeats (K92..K98)
    keep("K92", "I thought it was broken, no, actually it is fine."),
    keep("K93", "Delete the file the script created last night."),
    keep("K94", "For the team, for the company, for our customers."),
    keep("K95", "He kicked the ball, the ball hit the window."),
    keep("K96", "Check the logs, the logs will tell you."),
    keep("K97", "The dog chased the cat, the cat chased the mouse."),
    keep("K98", "She waited, and waited, and waited."),
    // Fronted subordinate/relative clauses ending in the same word the main clause starts with (K99..K113)
    keep("K99", "If you're going to fail, fail fast."),
    keep("K100", "Whatever you decide to cook, cook it slowly."),
    keep("K101", "When they want to leave, leave them alone."),
    keep("K102", "Whoever wants to speak, speak now."),
    keep("K103", "Anything you can print, print on the second floor."),
    keep("K104", "Once they finish, finish the cleanup yourself."),
    keep("K105", "If you need to vent, vent to me."),
    keep("K106", "What we need to test, test first."),
    keep("K107", "Whatever you build, build it to last."),
    keep("K108", "Whatever they ask, ask them to email it."),
    keep("K109", "Whatever you write, write it clearly."),
    keep("K110", "The more you practice, practice the hard parts."),
    keep("K111", "If the paint is dry, dry the brushes next."),
    keep("K112", "If the oven is hot, hot water works better."),
    keep("K113", "If it's broken, broken parts go in the red bin."),
    // Comma splices whose second noun phrase starts a new clause (K114..K116)
    keep("K114", "Fix the bug, the release can wait."),
    keep("K115", "Pack the tent, the car is outside."),
    keep("K116", "Charge the phone, the battery is at five percent."),
    // Fronted noun phrases with zero-relative clauses ending in the main clause's verb (K117..K120)
    keep(
        "K117",
        "The files you need to copy, copy them to the drive.",
    ),
    keep("K118", "Those reports we wanted to send, send them today."),
    keep("K119", "Every bug you can fix, fix it today."),
    keep("K120", "Things I should buy, buy them tonight."),
    // Sentence-initial emphatic short phrases followed by a comma (K121..K124)
    keep("K121", "Come on, come on, we're late."),
    keep("K122", "Hold on, hold on, let me check."),
    keep("K123", "Go on, go on, tell me more."),
    keep("K124", "Hang on, hang on, I'm coming."),
];

#[test]
fn corpus_meets_size_requirements() {
    let total = CORPUS.len();
    let stutters = CORPUS.iter().filter(|c| c.kind == Kind::Stutter).count();
    let must_keep = CORPUS.iter().filter(|c| c.kind == Kind::MustKeep).count();
    let false_starts = CORPUS.iter().filter(|c| c.kind == Kind::FalseStart).count();
    assert!(total >= 150, "expected >= 150 corpus lines, got {total}");
    assert!(
        must_keep >= 60,
        "expected >= 60 must-keep lines, got {must_keep}"
    );
    assert_eq!(stutters + must_keep + false_starts, total);
}

#[test]
fn clean_disfluency_corpus_stutters_and_must_keep() {
    let mode = Mode::clean();
    let mut stutter_total = 0usize;
    let mut stutter_fixed = 0usize;
    let mut keep_total = 0usize;
    let mut keep_broken = 0usize;
    let mut fs_total = 0usize;
    let mut fs_fixed = 0usize;
    let mut keep_detector_hits = Vec::new();
    let mut empty_outputs = Vec::new();
    let mut failures = Vec::new();

    for c in CORPUS {
        let actual = polish_with_rules(c.input, &mode, &[], Formatting::Plain).unwrap();
        if !c.input.trim().is_empty() && actual.trim().is_empty() {
            empty_outputs.push((c.id, c.input));
        }
        let ok = actual == c.expected;
        match c.kind {
            Kind::Stutter => {
                stutter_total += 1;
                if ok {
                    stutter_fixed += 1;
                } else {
                    failures.push(format!(
                        "STUTTER {}:\n  in:   {}\n  got:  {}\n  want: {}",
                        c.id, c.input, actual, c.expected
                    ));
                }
            }
            Kind::MustKeep => {
                keep_total += 1;
                if has_false_start_candidate(&actual) {
                    keep_detector_hits.push((c.id, actual.clone()));
                }
                if !ok {
                    keep_broken += 1;
                    failures.push(format!(
                        "KEEP    {}:\n  in:   {}\n  got:  {}\n  want: {}",
                        c.id, c.input, actual, c.expected
                    ));
                }
            }
            Kind::FalseStart => {
                fs_total += 1;
                if ok {
                    fs_fixed += 1;
                }
            }
        }
    }

    let pct = 100.0 * stutter_fixed as f64 / stutter_total.max(1) as f64;
    println!(
        "SCORE stutters={stutter_fixed}/{stutter_total} ({pct:.1}%) must_keep_broken={keep_broken}/{keep_total} false_starts_rules={fs_fixed}/{fs_total} keep_detector_hits={}/{keep_total} empty={}",
        keep_detector_hits.len(),
        empty_outputs.len()
    );
    for (id, text) in &keep_detector_hits {
        println!("DETECTOR_HIT {id}: {text}");
    }
    for msg in &failures {
        println!("{msg}");
    }

    assert!(
        empty_outputs.is_empty(),
        "non-empty inputs produced empty output: {empty_outputs:?}"
    );
    assert_eq!(
        keep_broken, 0,
        "{keep_broken}/{keep_total} must-keep lines broken"
    );
    for no_fire_id in [
        "K93", "K94", "K114", "K115", "K116", "K117", "K118", "K119", "K120",
    ] {
        assert!(
            !keep_detector_hits.iter().any(|(id, _)| *id == no_fire_id),
            "false-start detector must not fire on {no_fire_id}"
        );
    }
    // Fragment-after-scratch-that cases must stay unchanged under rules alone (never drop the verb).
    for (frag_input, forbidden_broken) in [
        (
            "Book a table for Friday, scratch that, for Saturday.",
            "For Saturday.",
        ),
        (
            "Pay the gas bill, scratch that, the water bill.",
            "The water bill.",
        ),
    ] {
        let got = polish_with_rules(frag_input, &mode, &[], Formatting::Plain).unwrap();
        assert_ne!(got, forbidden_broken, "rules dropped verb on {frag_input}");
        assert_eq!(
            got, frag_input,
            "rules must leave fragment scratch-that untouched: {frag_input}"
        );
    }
    // Acceptance guard must reject comma-splice cuts that merge two clauses into one broken clause.
    for (raw, bad_cut) in [
        (
            "Fix the bug, the release can wait.",
            "Fix the release can wait.",
        ),
        (
            "Pack the tent, the car is outside.",
            "Pack the car is outside.",
        ),
        (
            "Charge the phone, the battery is at five percent.",
            "Charge the battery is at five percent.",
        ),
    ] {
        assert_eq!(
            accept_clean_false_start_output(raw, bad_cut),
            None,
            "guard must reject comma-splice cut: {raw} -> {bad_cut}"
        );
    }
    assert!(
        stutter_fixed * 100 >= stutter_total * 95,
        "only {stutter_fixed}/{stutter_total} ({pct:.1}%) stutter lines fixed (need >= 95%)"
    );
}

/// Whatever run of words a model leaves out of a sentence that must stay, it stays.
#[test]
fn no_cut_a_model_asks_for_changes_a_must_keep_line() {
    let mut broken = Vec::new();
    for c in CORPUS.iter().filter(|c| c.kind == Kind::MustKeep) {
        let words: Vec<&str> = c.input.split_whitespace().collect();
        for from in 0..words.len() {
            for to in from + 1..=words.len() {
                let model = [&words[..from], &words[to..]].concat().join(" ");
                let out = match cuts_from_model(c.input, &model, &ModeKind::Clean) {
                    ModelRewrite::Whole(text) | ModelRewrite::Part { text, .. } => text,
                    ModelRewrite::Refused(_) => continue,
                };
                if out != c.input {
                    broken.push(format!("{}: {} -> {out}", c.id, c.input));
                }
            }
        }
    }
    broken.dedup();
    assert!(broken.is_empty(), "{}", broken.join("\n"));
}
