# Onset for iPhone

A native iPhone app with a keyboard of its own. The keyboard has a talk bar, in a compact and a full size: tap Dictate, talk, and the words appear in the text field you are in and are cleaned up when you stop.

It is in development and has never run on an iPhone. [docs/PARITY.md](../../docs/PARITY.md) says how far each part is, [DESIGN.md](DESIGN.md) is the spec, and [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md#iphone-app) says how the parts fit together.

## Build

You need a Mac with Xcode 27.2 or newer (the iOS 27 SDK), XcodeGen (`brew install xcodegen`) and [Blood](https://github.com/anomalyco/blood#get-started), in which the text engine is written. The app runs on iOS 26 and newer.

```sh
make check-ios
```

`make check-ios` builds the text engine, runs the tests of the shared Swift code on the Mac, compiles the app, the keyboard and the widgets for a device and for the simulator without signing, and checks their privacy manifests. It launches nothing. `scripts/ios-keyboard-taps.sh` then taps between the keys of the real keyboard in a simulator, which no test on the Mac can see.

While you work:

| Command | What it does |
| --- | --- |
| `swift test --package-path apps/ios` | The shared Swift tests alone. Seconds |
| `make ios-core` | The text engine and its Swift side. Run it after a change to `blood/core`, `blood/text`, `blood/mobile` or `OnsetText/Blood` |
| `cd apps/ios && xcodegen generate` | Writes `Onset.xcodeproj` from `project.yml`. Run it after adding a file |

A debug build opens on one screen with invented data when it is launched with `-stage history` (the names are in `App/Stage.swift`). `-stage bar -bar Listening` shows the states of the keyboard's bar, beginning with that one.

`Onset.xcodeproj`, the built text engine and the copy of its Swift side are not in git.

**Back to Rust.** Until the text engine in Blood has run on real iPhones, the one in Rust is a variable away: `ONSET_TEXT_ENGINE=rust make ios-core`, and build the app again. `make check-ios` and `scripts/ios-testflight.sh` read the same variable. It needs `rustup target add aarch64-apple-ios aarch64-apple-ios-sim`. The app and its data are the same for both.

## Run it on your own iPhone

No Apple account is written into the project. You bring your own team, and names that are yours, because a bundle id and an App Group belong to one team.

1. Choose a name of your own, such as `com.example.onset`, and use it in place of `app.onset.dictation`:

   | What | Now | Where |
   | --- | --- | --- |
   | App | `app.onset.dictation` | `project.yml` |
   | Keyboard | `app.onset.dictation.keyboard` | `project.yml`. It must start with the app's id |
   | Widgets | `app.onset.dictation.widgets` | `project.yml`. It must start with the app's id |
   | App Group | `group.app.onset.dictation` | `project.yml`, once for each of the three, and `AppGroup.id` in `Shared/Storage/AppGroup.swift` |

   All four App Group entries must be the same. If one differs, the keyboard does not see the app's settings, vocabulary and history.
2. Run `make ios-core`, then `cd apps/ios && xcodegen generate && open Onset.xcodeproj`.
3. In Xcode, sign in under Settings > Accounts. Then choose your team under Signing & Capabilities for Onset, OnsetKeyboard and OnsetWidgets. Xcode registers the ids and the App Group. `xcodegen generate` writes the project again, so the choice is gone after it. To keep it, pass the team on the command line instead: `xcodebuild -scheme Onset -allowProvisioningUpdates DEVELOPMENT_TEAM=<your team id> …`.
4. Connect the iPhone, trust the Mac, and turn on Developer Mode under Settings > Privacy & Security. Choose the iPhone in Xcode and press Run.
5. On the iPhone, open Onset once and allow the microphone. Then turn on the keyboard and Allow Full Access under Settings > Apps > Onset > Keyboards.

TestFlight and the App Store need a paid Apple Developer team. We have not tried whether a free one can sign the App Group.

### Through TestFlight

`scripts/ios-testflight.sh` builds, signs and uploads the app for the testers of your own team, without Xcode's account window and without a cable. Once, before the first upload:

1. In App Store Connect, make an API key with Admin access. Put `AuthKey.p8`, `key-id` and `issuer-id` in one folder outside the repository.
2. Register the three bundle ids and the App Group, and give the App Group to all three. The key cannot make an App Group: that takes the website.
3. Make the app record in App Store Connect. The key cannot do that either.

Then run it with `ONSET_IOS_TEAM` and `ONSET_ASC_DIR` set.

## How the keyboard records

iOS does not let a keyboard open the microphone the usual way. Apple's audio engine fails to start in a keyboard, with or without Full Access. So Onset tries this, in order:

1. **The Onset app, if it is already listening for the keyboard.** It keeps the microphone open for the time you chose, iOS shows the orange dot, and the keyboard shows its words.
2. **In the keyboard, through a hidden web view.** The web view loads a page that is part of Onset, never one from the internet. The page asks for the microphone the way a website does, and hands the sound to the keyboard. This needs Full Access, and the microphone allowed once in the app. It ends when you leave the app you are in or lock the iPhone. The page is loaded before you tap and waits a few minutes for the next text field, with the microphone closed. It does not work in Lockdown Mode.
3. **Opening the app, when neither works.** The keyboard says so and has a button that opens Onset. The app starts listening and you go back yourself. iOS has no public way to take you back, and Onset uses no private one.

Apple's on-device recognizer turns the sound into text. Onset brings no speech model, only a small one that tells voices apart for "Write only my voice" ([scripts/ios-own-voice](../../scripts/ios-own-voice/README.md)). iOS downloads the files for your language from Apple once.

### The risk with App Review

- **Recording in a keyboard is not something Apple documents or promises.** The web view uses public API only, and other dictation keyboards in the App Store are reported to record this way. An iOS update can end it, and App Review can refuse it. We found no statement from Apple about it, and no refusal for it. The app as the fallback is there for that day.
- **Opening Onset from the keyboard.** [Guideline 4.4.1](https://developer.apple.com/app-store/review/guidelines/#extensions) says a keyboard must not launch other apps besides Settings. An Apple engineer [reports from App Review](https://developer.apple.com/forums/thread/812091) that opening the keyboard's own app is allowed. Onset does it only after a tap on a button that says so.
- **The same guideline** wants a keyboard that types, can switch to the next keyboard, and works without Full Access and without the internet. That is why both sizes have real keys, and why the keys work without Full Access.
- **Listening in the background.** Guideline 2.5.4 allows background audio only for its purpose. A microphone kept open while nobody dictates is the part most likely to be questioned. It has a time limit, and it can be turned off.
- **Consent.** Guideline 2.5.14 wants a clear sign while recording. The talk bar is a dark capsule with a red dot and a moving waveform for as long as the microphone is open, and iOS shows its orange dot.

For a review, send a video of the keyboard recording, and say in the notes that sound is turned into text on the iPhone.

## Why it asks for Full Access

iOS puts two things a dictation keyboard needs behind one switch, Allow Full Access:

- the microphone,
- writing to the folder the keyboard shares with the Onset app, where History is.

The same switch would also let a keyboard use the internet. iOS warns about that in its own words, and it cannot tell you what a keyboard does with it. The Onset keyboard sends nothing. [PRIVACY.md](PRIVACY.md) says what is kept and where, and the source is here to check.

Without Full Access the keys work and Dictate explains what is missing.

## Code and data by others

[THIRD_PARTY.md](THIRD_PARTY.md) names them, and the app shows that page under About Onset. Rules for adding to it: MIT, Apache-2.0, BSD, CC-BY or public domain only, never GPL or AGPL. Say what it is, where it came from, which version, which licence, and what we changed. Copy the notice the licence asks for.
